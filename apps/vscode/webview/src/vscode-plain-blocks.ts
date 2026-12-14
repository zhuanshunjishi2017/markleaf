import { parseEditorMarkdown, type Editor } from '@markleaf/editor-core'
import { documentReplacement } from './vscode-text-edit'

type Doc = Editor['state']['doc']
type Transaction = Editor['state']['tr']

type Block = { start: number; line: string; pos: number; node: Doc }

// Stop at the first uncertain boundary. Earlier literal paragraphs can still
// be spliced safely even if a later definition or comment has no rendered node.
function locate(editor: Editor, doc: Doc, source: string, target: { offset: number } | { index: number }): Block | undefined {
  let index = 0, pos = 1, previousEnd = -1
  const lines = source.matchAll(/[^\r\n]+/g)
  for (const match of lines) {
    const line = match[0], start = match.index!
    if (!line.trim()) continue
    if (index >= doc.childCount || (previousEnd >= 0 && !/\n[^\S\n]*\n/.test(source.slice(previousEnd, start)))) return
    const node = doc.child(index)
    // Skip an intact pipe table without serializing it. Account for its
    // separator line and require contiguous source rows before advancing.
    if (node.type.name === 'table' && /^[ ]{0,3}\|/.test(line)) {
      let end = start + line.length
      for (let row = 0; row < node.childCount; row++) {
        const next = lines.next().value
        if (!next || !/^[ ]{0,3}\|/.test(next[0]) || !/^\r?\n$/.test(source.slice(end, next.index))) return
        if (!row && !/^\s*\|(?:[ \t]*:?-+:?[ \t]*\|)+[ \t]*$/.test(next[0])) return
        end = next.index + next[0].length
      }
      if ('offset' in target ? target.offset <= end : target.index === index) return
      previousEnd = end
      index++
      pos += node.nodeSize
      continue
    }
    if (!['paragraph', 'heading'].includes(node.type.name)) return
    const selected = 'index' in target ? index === target.index : target.offset >= start && target.offset <= start + line.length
    const prefix = node.type.name === 'heading' ? '#'.repeat(node.attrs.level) + ' ' : ''
    const literal = node.childCount === 1 && node.firstChild?.isText && !node.firstChild.marks.length
      && (prefix + node.firstChild.text === line || (line.includes('\\=') && line.replace(/\\=/g, '=') === node.firstChild.text))
    if (!literal && !inlineParagraph(editor, line)?.eq(node)) return
    if (selected) {
      if (node.type.name !== 'paragraph' || !inlineParagraph(editor, line)?.eq(node)) return
      return { start, line, pos, node }
    }
    pos += node.nodeSize
    index++
    previousEnd = start + line.length
  }
}

// Parse only independent text/emphasis. A changed line may never introduce
// new structural syntax, references, backticks, HTML, link targets or lists.
function inlineParagraph(editor: Editor, line: string) {
  if (line.length >= 65536) {
    if (!/^[\p{L}\p{N} .,!?，。！？、；：]+$/u.test(line) || /www\.|^ |^\d{1,9}\. | $/i.test(line)) return
    return editor.state.schema.node('paragraph', null, [editor.state.schema.text(line)])
  }
  if (!/^(?:[\p{L}\p{N}\p{M}\p{Extended_Pictographic} .,!?:;，。！？、；：*_'’“”"()（）%—–-]|\\=)+$/u.test(line) || /^\s| {2}$/.test(line)) return
  const blocks = editor.markdown?.parse(line).content
  if (blocks?.length !== 1 || blocks[0]?.type !== 'paragraph' || !blocks[0].content?.length) return
  const node = editor.state.schema.nodeFromJSON(blocks[0])
  if (node.content.content.every(child => child.isText && child.marks.every(mark => ['italic', 'bold'].includes(mark.type.name)))) return node
}

// A final plain paragraph can be located from the end even after thousands
// of complex blocks. Only skip blank lines and standalone reference definitions.
// HTML (including unclosed comments) can swallow an apparent paragraph.
function lastParagraph(source: string, line: string): number | undefined {
  if (source.includes('<')) return
  let end = source.length
  while (end > 0) {
    while (end && (source[end - 1] === '\r' || source[end - 1] === '\n')) end--
    const start = source.lastIndexOf('\n', end - 1) + 1
    const raw = source.slice(start, end)
    if (raw === line) {
      if (!start || /\r?\n\r?\n$/.test(source.slice(Math.max(0, start - 4), start))) return start
      return
    }
    if (!/^\[(?!\^)[^\[\]\r\n]+\]:[ \t]+\S+(?:[ \t]+"[^"]*")?$/.test(raw)) return
    end = start
  }
}

// With mixed Markdown there is no one-to-one correspondence between source
// lines and editor nodes. Probe all identical isolated lines in ONE parse.
// Hidden definitions, fenced code, comments and repeated prose cannot shift
// an edit onto the wrong occurrence. No probe text reaches the live editor.
function mixedParagraph(editor: Editor, doc: Doc, index: number, source: string, pos: number): Block | undefined {
  const node = doc.child(index)
  const line = node.firstChild?.text
  if (!line || node.childCount !== 1 || node.firstChild?.marks.length || !inlineParagraph(editor, line)?.eq(node)) return
  if (index === doc.childCount - 1) {
    const start = lastParagraph(source, line)
    if (start !== undefined) return { start, line, node, pos }
  }
  const marker = 'MarkLeafOffset' + crypto.randomUUID().replaceAll('-', '')
  let found = false
  const probe = source.replace(/[^\r\n]+/g, (raw, start: number) => {
    if (raw !== line || (start && !/\r?\n\r?\n$/.test(source.slice(Math.max(0, start - 4), start)))) return raw
    found = true
    return marker + start
  })
  if (!found) return
  try {
    const blocks = parseEditorMarkdown(editor, probe)?.content
    const candidate = blocks?.[index]
    const text = candidate?.content?.[0]?.text
    if (blocks?.length !== doc.childCount || candidate?.type !== 'paragraph' || candidate.content?.length !== 1
      || !text?.startsWith(marker)) return
    const start = Number(text.slice(marker.length))
    if (!Number.isSafeInteger(start) || !source.startsWith(line, start)) return
    return { start, line, node, pos }
  } catch {
    // The probe is optional. Fall back to normal serialization on a parser error.
    return
  }
}

// Retain only the last validated range, scoped to an immutable editor document.
const lastBlock = new WeakMap<Editor, { doc: Doc; source: string; block: Block }>()

export function applyPlainSourceEdit(editor: Editor, before: string, after: string): boolean {
  const change = documentReplacement(before, after)
  if (!change) return true
  const saved = lastBlock.get(editor)
  const block = saved?.doc === editor.state.doc && saved.source === before && change.start >= saved.block.start
    && change.end <= saved.block.start + saved.block.line.length ? saved.block
    : locate(editor, editor.state.doc, before, { offset: change.start })
  if (!block || change.end > block.start + block.line.length) return false
  const line = block.line.slice(0, change.start - block.start) + change.text + block.line.slice(change.end - block.start)
  const next = inlineParagraph(editor, line)
  if (!next || next.childCount !== block.node.childCount) return false
  for (let i = 0; i < next.childCount; i++) if (!block.node.child(i).sameMarkup(next.child(i))) return false
  const edit = documentReplacement(block.node.textContent, next.textContent)
  // Equal plain text can still move a bold/italic boundary between runs.
  if (!edit && !block.node.eq(next)) return false
  if (edit) {
    const tr = editor.state.tr.insertText(edit.text, block.pos + edit.start, block.pos + edit.end)
    if (!tr.doc.resolve(block.pos).parent.eq(next)) return false
    editor.view.dispatch(tr.setMeta('addToHistory', false).setMeta('preventUpdate', true))
  }
  lastBlock.set(editor, { doc: editor.state.doc, source: after, block: { ...block, line, node: next } })
  return true
}

export function sourceForPlainEdit(editor: Editor, transaction: Transaction, before: string): string | undefined {
  if (transaction.steps.length !== 1) return
  let range: { from: number; oldSize: number; newSize: number } | undefined
  let count = 0
  transaction.steps[0]!.getMap().forEach((from, to, newFrom, newTo) => {
    range = { from, oldSize: to - from, newSize: newTo - newFrom }
    count++
  })
  if (!range || count !== 1) return
  const { from, oldSize, newSize } = range
  const old = transaction.before.resolve(from), next = transaction.doc.resolve(from)
  if (old.depth !== 1 || next.depth !== 1 || old.parent.type.name !== 'paragraph' || next.parent.type !== old.parent.type
    || old.parentOffset + oldSize > old.parent.content.size || next.parentOffset + newSize > next.parent.content.size
    || next.parent.childCount !== 1 || !next.parent.firstChild?.isText || next.parent.firstChild.marks.length) return
  const saved = lastBlock.get(editor)
  const block = saved?.doc === transaction.before && saved.source === before && saved.block.pos === old.start()
    ? saved.block
    : locate(editor, transaction.before, before, { index: old.index(0) })
      ?? mixedParagraph(editor, transaction.before, old.index(0), before, old.start())
  if (!block || block.node.childCount !== 1 || block.node.firstChild?.marks.length) return
  const inserted = next.parent.textBetween(next.parentOffset, next.parentOffset + newSize)
  const raw = block.line
  const escaped = raw.includes('\\')
  function rawOffset(offset: number) {
    if (!escaped) return offset
    let i = 0
    while (offset-- > 0 && i < raw.length) i += raw[i] === '\\' ? 2 : 1
    return i
  }
  const line = block.line.slice(0, rawOffset(old.parentOffset)) + inserted + block.line.slice(rawOffset(old.parentOffset + oldSize))
  if (!inlineParagraph(editor, line)?.eq(next.parent)) return
  const source = before.slice(0, block.start) + line + before.slice(block.start + block.line.length)
  lastBlock.set(editor, { doc: transaction.doc, source, block: { ...block, line, node: next.parent } })
  return source
}
