#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SAMPLES="$ROOT_DIR/Samples"

require_contains() {
  grep -Fq "$2" "$1" || { echo "FAIL: $1 missing '$2'" >&2; exit 1; }
}

# 菜单里的每个示例都要真的打进了 bundle，清单以 SampleDocumentResource 为准。
for file in \
  alert-examples.md \
  yaml-front-matter-basic.md \
  yaml-front-matter-advanced.md \
  markdown-basics.md \
  lists-and-tasks.md \
  tables.md \
  code-blocks.md \
  math-formulas.md \
  mermaid-diagrams.md \
  footnotes-and-links.md \
  images.md \
  TypographyProjectionDemo.md; do
  test -s "$SAMPLES/$file" || { echo "FAIL: missing $file" >&2; exit 1; }
done

for alert in NOTE TIP IMPORTANT WARNING CAUTION; do
  require_contains "$SAMPLES/alert-examples.md" "> [!$alert]"
done
require_contains "$SAMPLES/yaml-front-matter-basic.md" 'tags:'
require_contains "$SAMPLES/yaml-front-matter-advanced.md" 'reviewers:'
require_contains "$SAMPLES/yaml-front-matter-advanced.md" 'custom:'

# 每个主题示例至少要演示自己那个主题的语法。
require_task_item() {
  grep -Eq '^- \[( |x)\] ' "$1" || { echo "FAIL: $1 has no task list item" >&2; exit 1; }
}

require_contains "$SAMPLES/markdown-basics.md" '**粗体**'
require_task_item "$SAMPLES/lists-and-tasks.md"
require_contains "$SAMPLES/tables.md" '> tablecaption:'
require_contains "$SAMPLES/tables.md" '| :---: |'
require_contains "$SAMPLES/code-blocks.md" '```python'
require_contains "$SAMPLES/math-formulas.md" '$$'
require_contains "$SAMPLES/math-formulas.md" '$E = mc^2$'
require_contains "$SAMPLES/mermaid-diagrams.md" '```mermaid'
require_contains "$SAMPLES/mermaid-diagrams.md" 'flowchart'
require_contains "$SAMPLES/footnotes-and-links.md" '[^1]'
require_contains "$SAMPLES/footnotes-and-links.md" '[^1]:'
require_contains "$SAMPLES/images.md" '![替代文字](地址)'

# 示例文档不绑定具体平台的快捷键，统一用菜单里的操作名。
if grep -nE '(Command|Cmd|⌘|Ctrl|Control|Option|Alt)\+' "$SAMPLES"/markdown-basics.md "$SAMPLES"/lists-and-tasks.md \
  "$SAMPLES"/tables.md "$SAMPLES"/code-blocks.md "$SAMPLES"/math-formulas.md "$SAMPLES"/mermaid-diagrams.md \
  "$SAMPLES"/footnotes-and-links.md "$SAMPLES"/images.md; then
  echo "FAIL: new samples must name menu actions instead of platform shortcuts" >&2
  exit 1
fi

echo "PASS"
