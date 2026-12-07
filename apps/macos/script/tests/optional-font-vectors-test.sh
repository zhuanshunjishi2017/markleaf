#!/usr/bin/env bash
set -euo pipefail

# 三端共用的可选字体测试样本（tests/fixtures/optional-fonts）在 macOS 这一侧的判据：
# 归档读取器、归档条目校验各跑一遍。安卓和 Windows 的测试读的是同一批文件、同一份期望。

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
REPO_DIR="$(cd "$ROOT_DIR/../.." && pwd)"
BUILD_DIR="$(mktemp -d "${TMPDIR:-/tmp}/markleaf-font-vectors-test.XXXXXX")"
trap 'rm -rf "$BUILD_DIR"' EXIT

cp "$ROOT_DIR/script/tests/OptionalFontVectorsTest.swift" "$BUILD_DIR/main.swift"

DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode-beta.app/Contents/Developer}" \
CLANG_MODULE_CACHE_PATH="$BUILD_DIR/module-cache" \
SWIFT_MODULECACHE_PATH="$BUILD_DIR/module-cache" \
xcrun swiftc \
  "$ROOT_DIR/Sources/MarkLeaf/Services/OptionalFontCatalog.swift" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/OptionalFontCatalog+Generated.swift" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/OptionalFontInstaller.swift" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/OptionalFontZipArchive.swift" \
  "$BUILD_DIR/main.swift" \
  -o "$BUILD_DIR/test"

"$BUILD_DIR/test" "$REPO_DIR/tests/fixtures/optional-fonts"
