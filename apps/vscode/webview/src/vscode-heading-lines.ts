import { getDocumentOutline, type Editor } from '@markleaf/editor-core'

// Match top-level headings in document order, including repeated names and
// Setext headings. Never mistake a fenced code example for a heading.
export function headingLines(editor: Editor, markdown: string) {
  const headings = getDocumentOutline(editor).filter(h => editor.state.doc.resolve(h.position).depth === 0)
  if (!headings.length || !editor.markdown) return []
  const result: (typeof headings[number] & { line: number })[] = []
  const source = markdown.replace(/\r\n?/g, '\n')
  const front = /^---[ \t]*\n(?:[^\n]*\n)*?(?:---|\.\.\.)[ \t]*(?:\n|$)/.exec(source)
  const start = front?.[0].length ?? 0
  let line = source.slice(0, start).split('\n').length - 1
  for (const token of editor.markdown.instance.lexer(source.slice(start))) {
    if (token.type === 'heading') {
      const heading = headings[result.length]
      if (!heading || heading.level !== token.depth) return []
      result.push({ ...heading, line })
    }
    line += token.raw.split('\n').length - 1
  }
  return result.length === headings.length ? result : []
}
