#!/usr/bin/env bash
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MANAGER="$ROOT_DIR/Sources/MarkLeaf/App/AppWindowManager.swift"
DELEGATE="$ROOT_DIR/Sources/MarkLeaf/App/AppDelegate.swift"
WINDOW="$ROOT_DIR/Sources/MarkLeaf/Views/EditorWindowController.swift"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

grep -Fq 'func restoreFullSession(explicitFile: String?)' "$MANAGER"
grep -Fq 'SessionStore.shared.loadLatest()' "$MANAGER"
grep -Fq 'restoreInitialTabIfNeeded' "$WINDOW"

# 启动分支：恢复会话成功后必须接着打开启动时缓存的文件。
# 回归背景：启动行为为「恢复上次会话」时，双击 / 「打开方式」传入的文件
# 早于 applicationDidFinishLaunching 到达并被缓存，随后被会话还原直接吞掉，
# 用户看到的永远是上次的会话而不是要打开的文件。
launch_body="$(sed -n '/let explicitFile = EditorSession.argumentValue("--open")/,/completeBootstrapAndEnsureInitialWindow()/p' "$DELEGATE")"
[ -n "$launch_body" ] || fail "launch sequence was not found in the app delegate"
grep -Fq 'if AppWindowManager.shared.restoreFullSession(explicitFile: explicitFile) {' <<<"$launch_body" \
  || fail "session restore must be the positive branch of the launch decision"
grep -Fq 'AppWindowManager.shared.openPendingLaunchDocuments()' <<<"$launch_body" \
  || fail "a restored session must still open the documents requested at launch"
grep -Fq 'AppWindowManager.shared.completeBootstrapAndEnsureInitialWindow()' <<<"$launch_body" \
  || fail "launches without a restored session must still create the initial window"
restore_line="$(grep -n 'restoreFullSession(explicitFile: explicitFile) {' <<<"$launch_body" | cut -d: -f1)"
pending_line="$(grep -n 'openPendingLaunchDocuments()' <<<"$launch_body" | cut -d: -f1)"
initial_line="$(grep -n 'completeBootstrapAndEnsureInitialWindow()' <<<"$launch_body" | cut -d: -f1)"
[ "$restore_line" -lt "$pending_line" ] && [ "$pending_line" -lt "$initial_line" ] \
  || fail "launch order must be restore, then pending documents, then the initial-window fallback"

# 管理器一侧：缓存的文件必须交给常规外部文件路由，而不是另写一条打开路径。
pending_body="$(sed -n '/func openPendingLaunchDocuments()/,/^    }/p' "$MANAGER")"
[ -n "$pending_body" ] || fail "openPendingLaunchDocuments was not found in the window manager"
grep -Fq 'bootstrapState.completeByRestoringSession()' <<<"$pending_body" \
  || fail "pending launch documents must come from the bootstrap cache"
grep -Fq 'openExternalDocuments(' <<<"$pending_body" \
  || fail "pending launch documents must go through the external document router"

echo "PASS: a restored session still opens the documents requested at launch"
