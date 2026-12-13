import { afterEach, expect, it, vi } from 'vitest'
import { createEditor, getMarkdown, formatCurrentCodeBlock, updateEditorMarkdown, getEditorStatus } from '../src/editor'
import { plainProseDocument } from '../src/long-document'

const editors: ReturnType<typeof createEditor>[] = []
function mount(text: string, readOnly = false) {
  const element = document.createElement('div')
  document.body.append(element)
  const editor = createEditor(element, text, readOnly)
  editors.push(editor)
  return editor
}
afterEach(() => {
  editors.splice(0).forEach(editor => editor.destroy())
  document.body.replaceChildren()
})

it.each([true, false])('image measurement never edits the document (readOnly=%s)', readOnly => {
  const editor = mount('Intro\n\n![p](p.png "markleaf:widthPct=50;ratio=1.6795;rotation=90")\n\nEnd', readOnly)
  const image = editor.view.dom.querySelector('img')!
  Object.defineProperties(image, { naturalHeight: { value: 1376 }, naturalWidth: { value: 2311 } })
  const before = editor.state.doc
  const update = vi.fn()
  editor.on('update', update)
  image.dispatchEvent(new Event('load'))
  expect(editor.state.doc).toBe(before)
  expect(update).not.toHaveBeenCalled()
})

it('does not normalize identifier escapes in code, front matter, or formulas', () => {
  const editor = mount('---\npath: a\\_b\n---\n\nHello\n\n```python\npath = r"a\\_b"\n```\n\n`ab\\_cd` and $x\\_y$ and foo_bar_baz')
  const md = getMarkdown(editor)
  for (const s of ['path: a\\_b', 'r"a\\_b"', '`ab\\_cd`', '$x\\_y$', 'foo_bar_baz']) expect(md).toContain(s)
})

it.each(['A $x$ suffix', 'A $x$ and $z$ suffix', 'a  \nmore text'])('maps composition to actual positions after %s', async first => {
  const editor = mount(first)
  editor.commands.setTextSelection(editor.state.doc.content.size - 1)
  const input = (type: string) => editor.view.dom.dispatchEvent(new CompositionEvent(type, { bubbles: true }))
  input('compositionstart')
  editor.view.dispatch(editor.state.tr.insertText('$y$中文'))
  input('compositionend')
  await new Promise(resolve => setTimeout(resolve, 30))
  expect(getMarkdown(editor)).toBe(first + '$y$中文')
  expect(editor.state.doc.firstChild!.content.content.at(-2)?.type.name).toBe('mathInline')
})

it('rejects a formatter result when the target changed while awaiting it', async () => {
  const editor = mount('```js\nconst x=1\n```')
  editor.commands.setTextSelection(3)
  const result = formatCurrentCodeBlock(editor)
  editor.view.dispatch(editor.state.tr.insertText('NEW', 7))
  expect(await result).toBe(false)
  expect(editor.state.doc.firstChild!.textContent).toBe('const NEWx=1')
})

it('keeps the logical caret when paragraphs are inserted above it', () => {
  const editor = mount('**Hello**\n\nKEEPab')
  editor.commands.setTextSelection(editor.state.doc.content.size - 2)
  updateEditorMarkdown(editor, 'New paragraph\n\n**Hello**\n\nKEEPab')
  editor.view.dispatch(editor.state.tr.insertText('Z'))
  expect(editor.state.doc.lastChild?.textContent).toBe('KEEPaZb')
})

it('reports column one at the beginning of a paragraph', () => {
  const editor = mount('Hello\n\nWorld')
  editor.commands.setTextSelection(8)
  expect(getEditorStatus(editor)).toMatchObject({ line: 2, column: 1 })
})

it('segments a long paragraph without changing its source, positions or history', () => {
  const source = '数据x '.repeat(70_000) + 'End'
  const editor = mount(source)
  expect(editor.view.dom.querySelectorAll('.markleaf-visual-break').length).toBeGreaterThan(1)
  expect(editor.state.doc.childCount).toBe(1)
  expect(editor.view.dom.querySelectorAll('.markleaf-cjk-autospace-space')).toHaveLength(0)
  expect(editor.state.doc.textContent).toBe(source)
  expect(editor.can().undo()).toBe(false)
  editor.commands.insertContentAt(32769, 'Z')
  expect(getMarkdown(editor)).toBe(source.slice(0, 32768) + 'Z' + source.slice(32768))
})

it('accepts hyphenated words in long prose but keeps Markdown boundaries in the parser', () => {
  const prefix = 'a'.repeat(65536) + '\n\n'
  expect(plainProseDocument(prefix + 'THE-END-末尾')?.content?.[1]?.content?.[0]?.text).toBe('THE-END-末尾')
  for (const tail of ['- list', '---', 'head\n---', 'a--b', 'abc-', 'www.example.com']) {
    expect(plainProseDocument(prefix + tail)).toBeUndefined()
  }
})
