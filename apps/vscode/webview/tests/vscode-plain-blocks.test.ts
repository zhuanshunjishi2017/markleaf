import { afterEach, expect, it } from 'vitest'
import { createEditor, getMarkdown, updateEditorMarkdown } from '@markleaf/editor-core'
import { applyPlainSourceEdit, sourceForPlainEdit } from '../src/vscode-plain-blocks'

const open: ReturnType<typeof createEditor>[] = []
function editor(source: string) {
  const element = document.createElement('div')
  document.body.append(element)
  const value = createEditor(element, source)
  open.push(value)
  return value
}
afterEach(() => { open.splice(0).forEach(e => e.destroy()); document.body.replaceChildren() })

it('updates the correct duplicate paragraph and preserves the other source bytes on a local edit', () => {
  const before = '# Heading\r\n\r\nhello world\r\n\r\nhello world\r\n'
  const after = before.replace('hello world', 'hello everyone')
  const view = editor(before)
  expect(applyPlainSourceEdit(view, before, after)).toBe(true)
  expect(getMarkdown(view)).toBe(getMarkdown(editor(after)))
  const pos = view.state.doc.content.size - 1
  const tr = view.state.tr.insertText('界', pos)
  expect(sourceForPlainEdit(view, tr, after)).toBe(after.replace('hello world', 'hello world界'))
})

it.each([
  ['hello', '# hello'], ['hello', '1. hello'], ['hello', '**hello**'],
  ['hello', '[a]: https://example.com'], ['hello', 'hello\n\nsecond'],
  ['# Intro\n\n`hello`', '# Intro\n\n`new`'],
])('defers structural or marked edits to the full Markdown parser', (before, after) => {
  const view = editor(before), old = view.state.doc
  expect(applyPlainSourceEdit(view, before, after)).toBe(false)
  expect(view.state.doc).toBe(old)
})

it('splices a literal edit without rewriting later references, code or comments', () => {
  const source = 'Hello\r\n\r\n~~~txt\r\na\\_b\r\n~~~\r\n\r\n[A][s]\r\n\r\n[s]: /link\r\n\r\n<!-- original -->\r\n'
  const view = editor(source)
  expect(sourceForPlainEdit(view, view.state.tr.insertText('X', 2), source)).toBe(source.replace('Hello', 'HXello'))
})

it('keeps escapes and emphasis intact across a local splice and an external edit', () => {
  const source = '0 **bold**\n\nA \\=\\= B\n'
  const view = editor(source)
  const next = sourceForPlainEdit(view, view.state.tr.insertText('Z', view.state.doc.content.size - 2), source)
  expect(next).toBe('0 **bold**\n\nA \\=\\= ZB\n')
  const after = source.replace('0', '0B')
  expect(applyPlainSourceEdit(view, source, after)).toBe(true)
  expect(view.getJSON()).toEqual(editor(after).getJSON())
})

it('preserves an untouched pipe table and CRLF when editing the following paragraph from either side', () => {
  const table = '| a |b|\r\n| :--- | ---: |\r\n|  a\\|b | 1234 |\r\n\r\n'
  const source = table + 'End'
  const view = editor(source)
  const edit = view.state.tr.insertText('Z', view.state.doc.content.size - 1)
  expect(sourceForPlainEdit(view, edit, source)).toBe(table + 'EndZ')
  expect(applyPlainSourceEdit(view, source, table + 'New')).toBe(true)
  expect(view.getJSON()).toEqual(editor(table + 'New').getJSON())
  expect(applyPlainSourceEdit(view, table + 'New', table.replace('1234', '123') + 'New')).toBe(false)
})

it('keeps definitions, comments, repeated lines, fences and CRLF across typing and undo', () => {
  const line = 'Last-line (12.5%)'
  const source = ['---\nkey: value\n---', '> quoted', '[click][r]', '~~~\n' + line + '\n~~~', line,
    '<!-- keep -->', line, '**End**', '[r]: https://example.org "title"'].join('\n\n').replace(/\n/g, '\r\n')
  const view = editor(source)
  let pos = 0
  view.state.doc.forEach((node, start) => { if (node.textContent === line) pos = start + node.nodeSize - 1 })
  const at = source.lastIndexOf(line) + line.length
  let current = source
  for (const text of ['Z', '界']) {
    const tr = view.state.tr.insertText(text, pos++)
    const next = sourceForPlainEdit(view, tr, current)!
    expect(next).toBe(current.slice(0, at) + (text === 'Z' ? 'Z' : 'Z界') + source.slice(at))
    view.view.dispatch(tr)
    current = next
  }
  expect(applyPlainSourceEdit(view, current, source)).toBe(true)
  expect(view.getJSON()).toEqual(editor(source).getJSON())
})

it.each([
  ['**one** two three', '**one two** three'],
  ['*one two* three', '*one* two three'],
])('keeps changed emphasis boundaries through the next local edit (%s)', (before, after) => {
  const view = editor(before)
  if (!applyPlainSourceEdit(view, before, after)) updateEditorMarkdown(view, after)
  expect(view.getJSON()).toEqual(editor(after).getJSON())
  const tr = view.state.tr.insertText('Z', view.state.doc.content.size - 1)
  const local = sourceForPlainEdit(view, tr, after)
  view.view.dispatch(tr)
  expect(local ?? getMarkdown(view)).toBe(after + 'Z')
})
