#!/usr/bin/env bash
# 用真实的 GApplication open 入口验证会话恢复和升级后第一次打开文件。
# 在 Linux 上构建 markleaf 并准备编辑器资源后执行。
set -euo pipefail
cd "$(dirname "$0")/../.."
binary=$(realpath "${1:-target/debug/markleaf}")
test -x "$binary"
export binary
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
export G_DEBUG=fatal-criticals GDK_BACKEND=x11 GSK_RENDERER=cairo WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1
for mode in newWindow newTab currentWindow duplicate;do
export HOME="$root/$mode" mode
export XDG_CONFIG_HOME=$HOME/config XDG_STATE_HOME=$HOME/state XDG_DATA_HOME=$HOME/data
mkdir -p "$XDG_CONFIG_HOME/markleaf" "$XDG_STATE_HOME/markleaf/session"
export manifest=$XDG_STATE_HOME/markleaf/session/manifest.json
echo '{"externalFileOpenMode":"'"${mode/duplicate/newWindow}"'","startupAction":"restoreSession"}' > "$XDG_CONFIG_HOME/markleaf/settings.json"
echo '{"windows":[{"tabs":["'"$HOME"'/old.md","'"$HOME"'/second.md"],"active_tab":1,"width":800,"height":640}]}' > "$manifest"
for f in old second incoming; do echo "# $f" > "$HOME/$f.md";done
echo "$mode $HOME"
timeout 22 dbus-run-session -- xvfb-run -a bash -s 2>"$HOME/bus.log" <<'RUN' || { cat "$HOME/log" "$HOME/bus.log"; exit 1; }
set -e
file=incoming
if [ "$mode" = duplicate ];then file=old;fi
"$binary" "$HOME/$file.md" >"$HOME/log" 2>&1 &
pid=$!
sleep 5
gdbus call --session --dest com.markleaf.MarkLeaf --object-path /com/markleaf/MarkLeaf --method org.gtk.Actions.Activate quit '[]' '{}'
wait $pid
RUN
python3 - <<'PY'
import json,os
m=json.load(open(os.environ['manifest']))
actual = [(w.get('activeTab'),[os.path.basename(t['path']) for t in w['tabs']]) for w in m['windows']]
expected = {
    'newWindow': [(1, ['old.md', 'second.md']), (0, ['incoming.md'])],
    'newTab': [(2, ['old.md', 'second.md', 'incoming.md'])],
    'currentWindow': [(1, ['old.md', 'incoming.md'])],
    'duplicate': [(0, ['old.md', 'second.md'])],
}[os.environ['mode']]
if sorted(actual) != sorted(expected):
    raise SystemExit(f'expected {expected}, got {actual}')
print('PASS', actual)
PY
done
