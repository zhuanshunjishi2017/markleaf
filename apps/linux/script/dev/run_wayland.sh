#!/usr/bin/env bash
# Run inside xvfb-run + dbus-run-session. Weston needs an X11 seat, GTK must use Wayland.
set -euo pipefail
probe=${1:?pass the path to the probe binary}
root=$(mktemp -d)
export XDG_RUNTIME_DIR="$root" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data"
export XDG_CACHE_HOME="$root/cache" XDG_STATE_HOME="$root/state"
export GSETTINGS_BACKEND=memory LIBGL_ALWAYS_SOFTWARE=1
weston --backend=x11-backend.so --shell=desktop-shell.so --renderer=pixman \
  --width=1600 --height=1100 --socket=ml-test --idle-time=0 >"$root/weston.log" 2>&1 &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || :
  wait "$pid" || :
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
for scenario in session_restore clipboard menu_state menu; do
  timeout 105 "$probe" "$scenario" 2>&1 | tee "$root/probe.log"
  grep -Fq '[probe] PASS' "$root/probe.log"
done
