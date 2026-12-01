#!/usr/bin/env bash
# 编辑区根滚动条的绘制权：macOS 不得用标准属性 scrollbar-color 定制滚动条。
# WKWebView 支持共享样式表的 ::-webkit-scrollbar（6px + 自动隐藏）；而 scrollbar-color
# 一旦出现就会压过它——滚动条回到系统传统宽度，自动隐藏也失效（见 1.7.9 的粗滚动条）。
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MANAGER="$ROOT_DIR/Sources/MarkLeaf/Services/StyleManager.swift"
SHARED="$ROOT_DIR/../../packages/editor-core/src/styles.css"

if grep -nE '^\s*[^/]*scrollbar-color\s*:' "$MANAGER" >/dev/null; then
  echo "FAIL: macOS style override must not inject scrollbar-color; it overrides ::-webkit-scrollbar in WKWebView" >&2
  grep -nE 'scrollbar-color\s*:' "$MANAGER" >&2
  exit 1
fi

# macOS 去掉 scrollbar-color 后，滚动条完全由共享样式接管：宽度与自动隐藏缺一不可。
# 选择器前面不能是标识符字符，确保匹配的是无条件生效的 ::-webkit-scrollbar，
# 而不是 html.markleaf-auto-hide-scrollbar::-webkit-scrollbar 这类带前缀的规则。
if ! tr '\n' ' ' < "$SHARED" \
   | grep -Eq '(^|[^[:alnum:]_-])::-webkit-scrollbar *\{ *width: *6px;'; then
  echo "FAIL: shared styles must size the editor scrollbar with ::-webkit-scrollbar" >&2
  exit 1
fi
if ! tr '\n' ' ' < "$SHARED" | grep -Eq 'html\.markleaf-auto-hide-scrollbar::\-webkit-scrollbar-thumb[^{]*\{[^}]*background-color:\s*transparent'; then
  echo "FAIL: auto-hide must make the scrollbar thumb transparent while idle" >&2
  exit 1
fi

echo "PASS"
