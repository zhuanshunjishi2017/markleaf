#!/usr/bin/env bash
# Use an installed VSIX. The development path is only the test harness.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
vsix="${1:?provide the VSIX path}"
cli="${2:?provide the VS Code CLI path}"
electron="${3:?provide the VS Code executable path}"
work="$(mktemp -d)"
vsix="$(cd "$(dirname "$vsix")" && pwd)/$(basename "$vsix")"
trap 'rm -rf "$work"' EXIT
export MARKLEAF_TEST_PROFILE="$work/user"
mkdir -p "$work/user/User" "$work/workspace" "$work/extensions" "$work/harness"
printf '%s\n' '{"update.mode":"none","extensions.autoUpdate":false,"telemetry.telemetryLevel":"off","git.enabled":false,"files.autoSave":"off","workbench.startupEditor":"none"}' > "$work/user/User/settings.json"
printf '%s\n' '{"name":"markleaf-test","publisher":"local","version":"0.0.1","engines":{"vscode":"^1.120.0"}}' > "$work/harness/package.json"
common=("--user-data-dir=$work/user" "--extensions-dir=$work/extensions")
"$cli" "${common[@]}" --install-extension "$vsix" --force
"$electron" "${common[@]}" --disable-updates --disable-telemetry --skip-welcome --skip-release-notes \
  --disable-workspace-trust --remote-debugging-address=127.0.0.1 --remote-debugging-port=0 \
  "--extensionDevelopmentPath=$work/harness" "--extensionTestsPath=$root/tests/installed/index.cjs" "$work/workspace"
test -f "$MARKLEAF_TEST_PROFILE/passed"
