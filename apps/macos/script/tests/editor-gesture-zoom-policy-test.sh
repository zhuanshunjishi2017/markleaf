#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BUILD_DIR="$(mktemp -d "${TMPDIR:-/tmp}/markleaf-gesture-zoom-test.XXXXXX")"
trap 'rm -rf "$BUILD_DIR"' EXIT

SDK_PATH="${SDKROOT:-$(xcrun --sdk macosx --show-sdk-path)}"
cp "$ROOT_DIR/script/tests/EditorGestureZoomPolicyTest.swift" "$BUILD_DIR/main.swift"
swiftc \
  -sdk "$SDK_PATH" \
  -module-cache-path "$BUILD_DIR/module-cache" \
  "$ROOT_DIR/Sources/MarkLeaf/Services/EditorGestureZoomPolicy.swift" \
  "$BUILD_DIR/main.swift" \
  -o "$BUILD_DIR/policy-test"

"$BUILD_DIR/policy-test"

# 宿主视图必须把捏合与 Control+滚轮都交给这个策略，而不是直接按原始增量缩放。
VIEW="$ROOT_DIR/Sources/MarkLeaf/Views/EditorWebContainerView.swift"
grep -Fq 'EditorGestureZoomPolicy.magnificationDelta(for: gestureEvent(event))' "$VIEW" || {
  echo "FAIL: magnify must go through EditorGestureZoomPolicy" >&2; exit 1; }
grep -Fq 'EditorGestureZoomPolicy.controlWheelDelta(for: gesture)' "$VIEW" || {
  echo "FAIL: control-wheel pinch must go through EditorGestureZoomPolicy" >&2; exit 1; }
grep -Fq 'super.magnify(with: event)' "$VIEW" || {
  echo "FAIL: magnify must be forwarded so it does not bubble to the window" >&2; exit 1; }
grep -Fq 'super.scrollWheel(with: event)' "$VIEW" || {
  echo "FAIL: zero-delta gesture wheel events must still reach WebKit" >&2; exit 1; }
