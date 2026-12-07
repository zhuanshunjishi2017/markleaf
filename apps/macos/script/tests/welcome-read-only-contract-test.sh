#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
MAC_WELCOME="$ROOT_DIR/macos/Welcome"
MAC_WINDOW_MANAGER="$ROOT_DIR/macos/Sources/MarkLeaf/App/AppWindowManager.swift"
WIN_WELCOME="$ROOT_DIR/windows/MarkLeaf/Resources"
WIN_DIALOGS="$ROOT_DIR/windows/MarkLeaf/UI/MainForm.Dialogs.cs"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

require_text() {
  local target="$1"
  local text="$2"
  local content
  if [[ -f "$target" ]]; then content="$(<"$target")"; else content="$target"; fi
  grep -Fq "$text" <<<"$content" || fail "missing '$text'"
}

reject_text() {
  local target="$1"
  local text="$2"
  local content
  if [[ -f "$target" ]]; then content="$(<"$target")"; else content="$target"; fi
  if grep -Fq "$text" <<<"$content"; then
    fail "unexpected '$text'"
  fi
}

# 取 Swift / C# 方法体：从声明那一行到第一个四空格缩进的右花括号。
method_body() {
  local file="$1"
  local declaration="$2"
  awk -v declaration="$declaration" '
    index($0, declaration) { inbody = 1 }
    inbody {
      print
      if ($0 ~ /^    }/) { exit }
    }
  ' "$file"
}

# 只读的交代必须在开头：读者要先知道这份文档为什么点不出光标，正文里的动手练习才讲得通。
require_in_opening() {
  local file="$1"
  local text="$2"
  local line
  line="$(awk -v text="$text" 'index($0, text) { print NR; exit }' "$file")"
  if [ -z "$line" ] || [ "$line" -gt 8 ]; then
    fail "$file must mention '$text' in its opening lines"
  fi
}

# 欢迎文档在 macOS、Windows、Android 上都以只读方式打开。它是介绍，不是练习文档；
# 可编辑的练习文档是「示例文档」。两套桌面文案各自成篇，但都照同一条规则写：
# 开头说明以只读打开、想动手先在「视图」菜单里关闭「只读模式」，不再把自己称作可编辑。
check_welcome() {
  local file="$1"
  local opens_read_only="$2"
  local how_to_unlock="$3"
  local editable_claim="$4"
  require_in_opening "$file" "$opens_read_only"
  require_in_opening "$file" "$how_to_unlock"
  reject_text "$file" "$editable_claim"
}

# macOS。菜单名与 NativeMenuBuilder / L10n 一致。
check_welcome "$MAC_WELCOME/welcome.zh-Hans.md" '这份文档以只读方式打开' '“视图”菜单中关闭“只读模式”' '可编辑文档'
check_welcome "$MAC_WELCOME/welcome.zh-Hant.md" '這份文件以唯讀方式開啟' '「檢視」選單中關閉「唯讀模式」' '可編輯文件'
check_welcome "$MAC_WELCOME/welcome.en.md" 'opens read-only' 'turn off Read-Only Mode in the View menu' 'editable introduction'
check_welcome "$MAC_WELCOME/welcome.ja.md" '読み取り専用で開かれ' '「表示」メニューの「読み取り専用モード」をオフ' '編集可能'

# Windows。菜单名取自 Locales/*.json（视图 / 只读模式及其译文）。
check_welcome "$WIN_WELCOME/welcome.md" '这份文档以只读方式打开' '“视图”菜单中关闭“只读模式”' '你可以试着修改其中的内容'
check_welcome "$WIN_WELCOME/welcome.zh-TW.md" '這份文件以唯讀方式開啟' '「檢視」選單中關閉「唯讀模式」' '你可以試著修改其中的內容'
check_welcome "$WIN_WELCOME/welcome.en-US.md" 'opens read-only' 'turn off Read-only Mode in the View menu' 'Try editing its content'
check_welcome "$WIN_WELCOME/welcome.ja-JP.md" '読み取り専用で開かれ' '「表示」メニューの「読み取り専用モード」をオフ' 'さまざまな書式や機能を試してみてください'

# 行为与文案要一起改：哪一端把欢迎文档改成可编辑，上面的文案就得跟着改。
require_text "$(method_body "$MAC_WINDOW_MANAGER" 'func openWelcome()')" 'isReadOnly: true'
require_text "$(method_body "$WIN_DIALOGS" 'private async Task ShowWelcomeAsync()')" 'document.IsReadOnly = true;'

echo "PASS"
