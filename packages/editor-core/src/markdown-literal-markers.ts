import type { Editor, JSONContent } from '@tiptap/core'

/** Only ordinary text owns literal-marker escaping. Never run compatibility
 * replacements across the serialized document, where code and URLs look alike. */
export function serializeWithLiteralMarkers(editor: Editor): string {
  if (!/==|_/u.test(editor.state.doc.textContent)) return editor.getMarkdown()
  const values: string[] = []
  const prefix = `\u0000markleaf-literal-`.concat(crypto.randomUUID(), '-')
  const marker = /={2,}|(?<=[\p{L}\p{N}])_(?=[\p{L}\p{N}])/gu
  function protect(node: JSONContent): JSONContent {
    const spec = editor.state.schema.nodes[node.type ?? '']?.spec
    if (spec?.code || spec?.atom || node.type === 'frontMatter'
      || node.marks?.some(mark => editor.state.schema.marks[mark.type]?.spec.code)) return node
    if (node.type === 'text' && node.text) {
      const text = node.text.replace(marker, literal => {
        const index = values.push(literal === '_' ? '_' : '\\='.repeat(literal.length)) - 1
        return prefix + index + '\u0000'
      })
      return { ...node, text }
    }
    return node.content ? { ...node, content: node.content.map(protect) } : node
  }
  const markdown = editor.markdown!.serialize(protect(editor.getJSON()))
  return values.length ? markdown.replace(new RegExp(prefix + '(\\d+)\\u0000', 'g'),
    (token, index: string) => values[Number(index)] ?? token) : markdown
}
