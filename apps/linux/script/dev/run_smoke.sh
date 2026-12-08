#!/usr/bin/env bash
# 容器内无头运行(smoke / probe):手动起 Xvfb(绕开 xvfb-run 包装脚本在容器 TTY
# 下的挂起问题),设置 DISPLAY 与 WebKit 沙箱豁免(容器无 user namespace),
# 跑完指定的 bin 后回收 Xvfb。
# 用法: run_smoke.sh <bin 名> [参数...]
set -u

bin="${1:-smoke}"
[ $# -gt 0 ] && shift
DISPLAY_ID=${MARKLEAF_SMOKE_DISPLAY:-:97}
Xvfb "$DISPLAY_ID" -screen 0 1024x768x24 -nolisten tcp &
xvfb_pid=$!

sleep 1
export DISPLAY="$DISPLAY_ID"
# 只用 X11 后端:GTK 默认先试 Wayland,宿主机上有桌面会话时(SSH 会话带着 XDG_RUNTIME_DIR,
# 合成器套接字是默认名 wayland-0)即使设了 DISPLAY 也会连到真实桌面——窗口弹到用户的屏幕上,
# 剪贴板写的也是用户桌面的那一份。
export GDK_BACKEND=x11
# 沙箱豁免:容器无 user namespace;合成模式关闭:xvfb 无 GPU,加速合成出空帧。
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1
export WEBKIT_DISABLE_COMPOSITING_MODE=1
# 2.42+ 的 DMABUF 渲染器在无 GPU 显示下出空白帧。
export WEBKIT_DISABLE_DMABUF_RENDERER=1
# GTK4 GL 渲染器在 Xvfb(无 GLX/EGL)下出空白帧;强制 Cairo 软件渲染。
export GSK_RENDERER=cairo

set +e
cargo run --bin "$bin" -- "$@"
rc=$?

kill "$xvfb_pid" 2>/dev/null || true
wait "$xvfb_pid" 2>/dev/null || true
exit "$rc"
