#!/usr/bin/env bash
# Run inside xvfb-run + dbus-run-session. Weston needs an X11 seat, GTK must use Wayland.
set -euo pipefail
probe=${1:?pass the path to the probe binary}
# Each scenario gets its own compositor, socket and settings. Closing the last
# GTK client can tear down the compositor on Ubuntu 24.04.
run_scenario() (
  scenario=$1
  root=$(mktemp -d)
  export XDG_RUNTIME_DIR="$root" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data"
  export XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state"
  export GSETTINGS_BACKEND=memory LIBGL_ALWAYS_SOFTWARE=1
  weston --backend=x11-backend.so --shell=kiosk-shell.so --renderer=pixman \
    --width=1600 --height=1100 --socket=ml-test --idle-time=0 >"$root/weston.log" 2>&1 &
  pid=$!
  cleanup() {
    local status=$?
    kill "$pid" 2>/dev/null || :
    wait "$pid" || :
    if [[ "$status" != 0 ]]; then cat "$root/weston.log" >&2; fi
    rm -rf -- "$root"
  }
  trap cleanup EXIT
  for i in {1..100}; do
    [[ -S "$root/ml-test" ]] && break
    sleep .1
  done
  [[ -S "$root/ml-test" ]] || { cat "$root/weston.log"; exit 1; }
  export WAYLAND_DISPLAY=ml-test GDK_BACKEND=wayland GSK_RENDERER=cairo
  export WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1
  timeout 105 "$probe" "$scenario" 2>&1 | tee "$root/probe.log"
  grep -Fq "[probe] PASS $scenario" "$root/probe.log"
)

for scenario in session_restore clipboard menu_state menu; do
  run_scenario "$scenario"
done
