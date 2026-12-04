#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BUILD_DIR="$(mktemp -d "${TMPDIR:-/tmp}/markleaf-startup-bootstrap-test.XXXXXX")"
trap 'rm -rf "$BUILD_DIR"' EXIT

SDK_PATH="${SDKROOT:-$(xcrun --sdk macosx --show-sdk-path)}"
cp "$ROOT_DIR/script/tests/StartupBootstrapStateTest.swift" "$BUILD_DIR/main.swift"
swiftc \
  -sdk "$SDK_PATH" \
  -module-cache-path "$BUILD_DIR/module-cache" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/StartupBootstrapState.swift" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/ExternalFileOpenMode.swift" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/IncomingFileRoutingPolicy.swift" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/IncomingFileRouter.swift" \
  "$BUILD_DIR/main.swift" \
  -o "$BUILD_DIR/bootstrap-test"

"$BUILD_DIR/bootstrap-test"
