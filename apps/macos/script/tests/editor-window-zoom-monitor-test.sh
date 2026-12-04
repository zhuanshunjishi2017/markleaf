#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CONTROLLER="$ROOT_DIR/Sources/MarkLeaf/Views/EditorWindowController.swift"

grep -Fq 'NSEvent.addLocalMonitorForEvents(matching: .scrollWheel)' "$CONTROLLER" || {
  echo "FAIL: Control-wheel events must be observed at the window boundary" >&2
  exit 1
}
grep -Fq 'handleZoomScrollWheel(event)' "$CONTROLLER" || {
  echo "FAIL: the window monitor must route Control-wheel events to the editor" >&2
  exit 1
}
echo "PASS"
