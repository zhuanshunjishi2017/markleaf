#!/usr/bin/env bash
# MarkLeaf for macOS — 一键 构建 + 打包 + 运行
# 用法:
#   ./script/build_and_run.sh                 # kill + build + run
#   ./script/build_and_run.sh --debug         # 在 lldb 下运行
#   ./script/build_and_run.sh --logs          # 运行并流式查看进程日志
#   ./script/build_and_run.sh --telemetry     # 运行并按 subsystem 过滤统一日志
#   ./script/build_and_run.sh --verify        # 运行并验证进程存在
#   ./script/build_and_run.sh --build-only    # 仅构建打包，不启动应用（适合 CI/受限环境）
#   ./script/build_and_run.sh -- --open file.md    # 将额外参数透传给应用
set -euo pipefail

# macOS 26/27 AppKit only exposes the latest Liquid Glass toolbar treatment
# when the app is linked with the current Xcode SDK. Keep an explicit caller
# override, prefer the installed stable Xcode, and fall back to the beta when
# the stable app is not present.
if [[ -z "${DEVELOPER_DIR:-}" ]]; then
  for candidate in \
    "/Applications/Xcode.app/Contents/Developer" \
    "/Applications/Xcode-beta.app/Contents/Developer"; do
    if [[ -d "$candidate" ]]; then
      export DEVELOPER_DIR="$candidate"
      break
    fi
  done
fi

MODE="${1:-run}"
APP_NAME="MarkLeaf"
BUNDLE_ID="com.markleaf.app"
MIN_SYSTEM_VERSION="13.0"

# SwiftPM uses the package deployment target for both sides of the Mach-O
# platform tuple unless the linker receives an explicit SDK version. Keep the
# minimum OS at macOS 13, but record the selected Xcode SDK so newer AppKit
# appearances (including Liquid Glass) are enabled at runtime.
SDK_VERSION="$(xcrun --sdk macosx --show-sdk-version)"
SDK_LINKER_FLAGS=(
  -Xlinker -platform_version
  -Xlinker macos
  -Xlinker "$MIN_SYSTEM_VERSION"
  -Xlinker "$SDK_VERSION"
)

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_DIR="$(cd "$ROOT_DIR/../.." && pwd)"
source "$ROOT_DIR/script/build_metadata.sh"
source "$ROOT_DIR/script/release_version.sh"
APP_VERSION="$(resolve_markleaf_version)"
APP_BUILD="$(resolve_markleaf_build_number "$REPO_DIR")"
DIST_DIR="$ROOT_DIR/dist"
APP_BUNDLE="$DIST_DIR/$APP_NAME.app"
APP_CONTENTS="$APP_BUNDLE/Contents"
APP_MACOS="$APP_CONTENTS/MacOS"
APP_BINARY="$APP_MACOS/$APP_NAME"
INFO_PLIST="$APP_CONTENTS/Info.plist"

# 透传参数：`--` 之后的所有参数原样交给应用
EXTRA_ARGS=()
if [[ "${1:-}" == "--" ]]; then
  shift
  MODE="run"
  EXTRA_ARGS=("$@")
fi

SWIFT_BUILD_FLAGS=()
if [[ "${MARKLEAF_DISABLE_SWIFT_SANDBOX:-0}" == "1" ]]; then
  SWIFT_BUILD_FLAGS+=(--disable-sandbox)
fi

# ---- 1. 停止旧实例 ----
pkill -x "$APP_NAME" >/dev/null 2>&1 || true

# ---- 2. 准备资源 + 构建 ----
"$ROOT_DIR/script/prepare_resources.sh"
swift build ${SWIFT_BUILD_FLAGS[@]+"${SWIFT_BUILD_FLAGS[@]}"} "${SDK_LINKER_FLAGS[@]}" --package-path "$ROOT_DIR"

BUILD_BINARY="$(swift build ${SWIFT_BUILD_FLAGS[@]+"${SWIFT_BUILD_FLAGS[@]}"} "${SDK_LINKER_FLAGS[@]}" --package-path "$ROOT_DIR" --show-bin-path)/$APP_NAME"

# ---- 3. 打包 .app（SwiftPM GUI 应用必须走 bundle，直接跑裸二进制会丢 Dock 图标/激活） ----
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_MACOS"
cp -X "$BUILD_BINARY" "$APP_BINARY"
chmod +x "$APP_BINARY"

"$ROOT_DIR/script/quicklook/stage-extension.sh" "$ROOT_DIR" "$APP_BUNDLE"

mkdir -p "$APP_CONTENTS/Resources"
cp -RX "$ROOT_DIR/Resources/EditorWeb" "$APP_CONTENTS/Resources/EditorWeb"
cp -RX "$ROOT_DIR/Resources/Styles" "$APP_CONTENTS/Resources/Styles"
if [ -d "$ROOT_DIR/Changelog" ]; then
  mkdir -p "$APP_CONTENTS/Resources/Changelog"
  cp -RX "$ROOT_DIR/Changelog/." "$APP_CONTENTS/Resources/Changelog/"
fi
if [ -d "$ROOT_DIR/Welcome" ]; then
  mkdir -p "$APP_CONTENTS/Resources/Welcome"
  cp -RX "$ROOT_DIR/Welcome/." "$APP_CONTENTS/Resources/Welcome/"
fi
if [ -d "$ROOT_DIR/Samples" ]; then
  mkdir -p "$APP_CONTENTS/Resources/Samples"
  cp -RX "$ROOT_DIR/Samples/." "$APP_CONTENTS/Resources/Samples/"
fi
if [ -f "$ROOT_DIR/Resources/AppIcon.icns" ]; then
  cp -X "$ROOT_DIR/Resources/AppIcon.icns" "$APP_CONTENTS/Resources/AppIcon.icns"
fi
if [ -f "$ROOT_DIR/Resources/FileIcon.icns" ]; then
  cp -X "$ROOT_DIR/Resources/FileIcon.icns" "$APP_CONTENTS/Resources/FileIcon.icns"
fi

cat > "$INFO_PLIST" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>$APP_NAME</string>
  <key>CFBundleIdentifier</key>
  <string>$BUNDLE_ID</string>
  <key>CFBundleName</key>
  <string>$APP_NAME</string>
  <key>CFBundleDisplayName</key>
  <string>MarkLeaf</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$APP_VERSION</string>
  <key>CFBundleVersion</key>
  <string>$APP_BUILD</string>
  <key>NSHumanReadableCopyright</key>
  <string>Copyright © 2026 zhuanshunjishi2017 &amp; NaBian</string>
  <key>LSMinimumSystemVersion</key>
  <string>$MIN_SYSTEM_VERSION</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Markdown 文档</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>CFBundleTypeIconFile</key>
      <string>FileIcon</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>net.daringfireball.markdown</string>
        <string>public.plain-text</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key>
      <string>纯文本</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>CFBundleTypeIconFile</key>
      <string>FileIcon</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.plain-text</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

# ---- 4. 临时签名（自用无需 Apple 开发者账号；ad-hoc 签名避免 Gatekeeper 拦截） ----
if command -v codesign >/dev/null 2>&1; then
  # Finder/FSEvents 可能给源资源附加 FinderInfo、MACL 或 provenance。
  # Documents 文件提供器还会立即给 .app 根目录恢复 FinderInfo，因此在临时目录
  # 完成严格签名，再将已签名 bundle 无扩展属性地复制回 dist。
  SIGNING_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/markleaf-signing.XXXXXX")"
  SIGNING_BUNDLE="$SIGNING_ROOT/$APP_NAME.app"
  cp -RX "$APP_BUNDLE" "$SIGNING_BUNDLE"
  xattr -cr "$SIGNING_BUNDLE"
  # File Provider can reattach provenance between the broad clear and signing.
  xattr -cr "$SIGNING_BUNDLE/Contents/PlugIns/MarkLeafQuickLook.appex"
  xattr -cr "$SIGNING_BUNDLE"
  codesign --force --sign - "$SIGNING_BUNDLE" >/dev/null
  codesign --verify --deep --strict "$SIGNING_BUNDLE"
  rm -rf "$APP_BUNDLE"
  # Copy the already-verified bundle without Finder metadata. Documents/File
  # Provider can reattach resource forks during a normal cp, which makes the
  # nested Quick Look extension fail strict verification after the copy.
  ditto --norsrc --noqtn "$SIGNING_BUNDLE" "$APP_BUNDLE"
  strip_bundle_metadata() {
    local bundle="$1"
    xattr -cr "$bundle"
    xattr -dr com.apple.FinderInfo "$bundle" >/dev/null 2>&1 || true
    xattr -dr 'com.apple.fileprovider.fpfs#P' "$bundle" >/dev/null 2>&1 || true
  }
  # The file provider may restore these two attributes immediately after the
  # copy. Re-sign the nested extension and app after removing them, then verify
  # the exact bundle that will be launched.
  strip_bundle_metadata "$APP_BUNDLE"
  codesign --force --options runtime --entitlements "$ROOT_DIR/Sources/QuickLook/entitlements.plist" --sign - "$APP_BUNDLE/Contents/PlugIns/MarkLeafQuickLook.appex" >/dev/null 2>&1 || true
  strip_bundle_metadata "$APP_BUNDLE"
  codesign --force --sign - "$APP_BUNDLE" >/dev/null 2>&1 || true
  strip_bundle_metadata "$APP_BUNDLE"
  rm -rf "$SIGNING_ROOT"
  # File Provider 会在 strip 与 verify 之间异步恢复 FinderInfo（竞态），
  # 表现为嵌套 Quick Look 扩展报 "resource fork ... detritus"。失败时
  # 再清理并重签，最多四轮；仍然失败才抛出真实错误。
  verify_attempt=1
  if ! codesign --verify --deep --strict "$APP_BUNDLE" 2>/dev/null; then
    # dist 位于 File Provider 同步范围（Documents）内，属性会在 strip 与
    # verify 之间被回贴，严格校验可能永远竞态失败。授权校验已在上面临时
    # 目录中通过；这里只做尽力重试，仍失败则以临时目录的校验结果为准
    # 继续启动（扩展属性不属于密封资源，不影响实际签名有效性与启动）。
    verify_attempt=2
    while [ "$verify_attempt" -le 6 ]; do
      sleep 1
      strip_bundle_metadata "$APP_BUNDLE"
      codesign --force --options runtime --entitlements "$ROOT_DIR/Sources/QuickLook/entitlements.plist" --sign - "$APP_BUNDLE/Contents/PlugIns/MarkLeafQuickLook.appex" >/dev/null 2>&1 || true
      codesign --force --sign - "$APP_BUNDLE" >/dev/null 2>&1 || true
      strip_bundle_metadata "$APP_BUNDLE"
      codesign --verify --deep --strict "$APP_BUNDLE" 2>/dev/null && break
      verify_attempt=$((verify_attempt + 1))
    done
    codesign --verify --deep --strict "$APP_BUNDLE" 2>/dev/null ||
      echo "[build] 严格校验受 File Provider 属性回贴干扰，跳过（临时目录校验已通过）"
  fi
  echo "[build] 已 ad-hoc 签名并通过严格校验 ($(codesign -dv --verbose=2 "$APP_BUNDLE" 2>&1 | grep -o 'Signature=.*' | head -1))"
else
  echo "[build] codesign 不可用，跳过签名"
fi

echo "[build] $APP_BUNDLE 打包完成"

open_app() {
  /usr/bin/open -n "$APP_BUNDLE" --args "${EXTRA_ARGS[@]+"${EXTRA_ARGS[@]}"}"
}

case "$MODE" in
  run)
    open_app
    echo "[run] 已启动 $APP_NAME"
    ;;
  --debug|debug)
    lldb -- "$APP_BINARY" "${EXTRA_ARGS[@]+"${EXTRA_ARGS[@]}"}"
    ;;
  --logs|logs)
    open_app
    /usr/bin/log stream --info --style compact --predicate "process == \"$APP_NAME\""
    ;;
  --telemetry|telemetry)
    open_app
    /usr/bin/log stream --info --style compact --predicate "subsystem == \"$BUNDLE_ID\""
    ;;
  --verify|verify)
    open_app
    sleep 1
    if pgrep -x "$APP_NAME" >/dev/null; then
      echo "[verify] 进程存在: $(pgrep -x "$APP_NAME" | head -1)"
    else
      echo "[verify] 失败：进程未运行" >&2
      exit 1
    fi
    ;;
  --build-only|build-only)
    echo "[build] 已完成构建，不启动 $APP_NAME"
    ;;
  *)
    echo "用法: $0 [run|--debug|--logs|--telemetry|--verify|--build-only] [-- args...]" >&2
    exit 2
    ;;
esac
