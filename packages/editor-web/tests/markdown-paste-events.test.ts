import { afterEach, expect, it, vi } from 'vitest'
import type { EditorMessage, HostMessage } from '../src/protocol'

const shell = `
  <div id="app">
    <form id="find-bar" hidden>
      <input id="find-input" />
      <input id="replace-input" hidden />
      <input id="find-case" type="checkbox" />
      <input id="find-whole" type="checkbox" />
      <span id="find-case-text"></span>
      <span id="find-whole-text"></span>
      <span id="find-result"></span>
      <button id="find-previous" type="button"></button>
      <button id="find-next" type="button"></button>
      <button id="replace-one" type="button" hidden></button>
      <button id="replace-all" type="button" hidden></button>
      <button id="find-close" type="button"></button>
    </form>
    <div id="editor"></div>
    <div id="source-editor" hidden></div>
    <button id="source-toggle" type="button" hidden></button>
  </div>
`

if (!globalThis.ClipboardEvent) {
  globalThis.ClipboardEvent = class ClipboardEvent extends Event {} as unknown as typeof ClipboardEvent
}

afterEach(() => {
  window.dispatchEvent(new Event('unload'))
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.resetModules()
  document.body.innerHTML = ''
  delete window.chrome
})

async function createHarness(markdown = ''): Promise<{
  messages: EditorMessage[]
  send: (type: HostMessage['type'], payload?: unknown, requestId?: string) => void
  snapshot: () => string
  editorDom: () => HTMLElement
}> {
  document.body.innerHTML = shell
  vi.stubGlobal('matchMedia', () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }))
  const messages: EditorMessage[] = []
  let receiveFromHost: ((event: MessageEvent<HostMessage>) => void) | undefined
  window.chrome = {
    webview: {
      hostPlatform: 'macOS',
      postMessage(message) {
        messages.push(message)
      },
      addEventListener(_type, listener) {
        receiveFromHost = listener
      },
    },
  }
  await import('../src/main')
  expect(receiveFromHost).toBeDefined()
  const send = (type: HostMessage['type'], payload?: unknown, requestId?: string) => {
    receiveFromHost!(new MessageEvent('message', { data: {
      protocolVersion: 1,
      type,
      requestId,
      documentId: 'markdown-paste-event-test',
      revision: 0,
      payload,
    } as HostMessage }))
  }
  send('loadDocument', { markdown })
  const snapshot = () => {
    const requestId = crypto.randomUUID()
    send('requestSnapshot', undefined, requestId)
    const response = messages.find((message) => message.requestId === requestId)
    expect(response?.type).toBe('snapshot')
    return (response!.payload as { markdown: string }).markdown
  }
  return {
    messages,
    send,
    snapshot,
    editorDom: () => document.querySelector<HTMLElement>('.ProseMirror')!,
  }
}

function dispatchPaste(target: HTMLElement, plainText: string, html = ''): Event {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', {
    value: {
      items: [],
      files: [],
      types: html ? ['text/plain', 'text/html'] : ['text/plain'],
      getData(type: string) {
        if (type === 'text/plain' || type === 'text') return plainText
        if (type === 'text/html') return html
        return ''
      },
    },
  })
  target.dispatchEvent(event)
  return event
}

it('handles one browser Markdown paste exactly once', async () => {
  const harness = await createHarness()

  const event = dispatchPaste(harness.editorDom(), '# Browser heading')

  expect(event.defaultPrevented).toBe(true)
  expect(harness.snapshot().trimEnd()).toBe('# Browser heading')
  expect(harness.editorDom().querySelectorAll('h1')).toHaveLength(1)
})

it('does not resume a visual inline pairing after a source-mode round trip', async () => {
  const harness = await createHarness()
  const getEditor = () => (harness.editorDom() as HTMLElement & {
    editor: import('@markleaf/editor-core').Editor
  }).editor
  const type = (text: string) => {
    const editor = getEditor()
    for (const character of text) {
      const { from, to } = editor.state.selection
      const handled = editor.view.someProp('handleTextInput', handler => handler(
        editor.view, from, to, character, () => editor.state.tr.insertText(character, from, to),
      ))
      if (!handled) editor.view.dispatch(editor.state.tr.insertText(character, from, to))
    }
  }
  type('*正文')
  harness.send('command', { command: 'toggleSourceMode' })
  harness.send('command', { command: 'toggleSourceMode' })
  getEditor().commands.setTextSelection(4)
  type('*')
  expect(harness.editorDom().textContent).toBe('*正文*')
  expect(harness.editorDom().querySelector('em')).toBeNull()
  const saved = harness.snapshot()
  harness.send('loadDocument', { markdown: saved })
  expect(harness.editorDom().textContent).toBe('*正文*')
  expect(harness.editorDom().querySelector('em')).toBeNull()
})

it('keeps a rich browser link on the HTML paste path', async () => {
  const harness = await createHarness()

  const event = dispatchPaste(
    harness.editorDom(),
    'OpenAI',
    '<p><a href="https://openai.com">OpenAI</a></p>',
  )

  expect(event.defaultPrevented).toBe(true)
  expect(harness.editorDom().querySelector('a')?.getAttribute('href')).toBe('https://openai.com')
})

it('keeps the browser paste handler after loading a replacement document', async () => {
  const harness = await createHarness('first')
  harness.send('loadDocument', { markdown: 'replacement' })

  dispatchPaste(harness.editorDom(), '- one\n- two')

  expect(harness.snapshot()).toContain('- one\n- two')
  expect(harness.editorDom().querySelectorAll('ul > li')).toHaveLength(2)
})

it('executes native pasteMarkdown and pasteClipboard commands', async () => {
  const harness = await createHarness()
  harness.send('command', { command: 'pasteMarkdown', text: '# Native heading' }, 'markdown')
  harness.send('command', {
    command: 'pasteClipboard',
    text: 'OpenAI',
    html: '<p><a href="https://openai.com">OpenAI</a></p>',
  }, 'clipboard')

  expect(harness.messages.find((message) => message.requestId === 'markdown')?.payload)
    .toEqual({ success: true, outcome: 'markdown' })
  expect(harness.messages.find((message) => message.requestId === 'clipboard')?.payload)
    .toEqual({ success: true, outcome: 'formatted' })
  expect(harness.editorDom().querySelectorAll('h1')).toHaveLength(1)
  expect(harness.editorDom().querySelector('a')?.getAttribute('href')).toBe('https://openai.com')
})

it('keeps source-mode native clipboard text literal', async () => {
  const harness = await createHarness('before')
  harness.send('command', { command: 'toggleSourceMode' })
  harness.send('command', {
    command: 'pasteClipboard',
    text: '# literal source',
    html: '<h1>literal source</h1>',
  }, 'source-paste')
  harness.send('command', {
    command: 'pasteMarkdown',
    text: '**still literal source**',
  }, 'source-markdown')

  expect(harness.messages.find((message) => message.requestId === 'source-paste')?.payload)
    .toEqual({ success: true, outcome: 'plainText' })
  expect(harness.messages.find((message) => message.requestId === 'source-markdown')?.payload)
    .toEqual({ success: true, outcome: 'plainText' })
  expect(harness.snapshot()).toContain('# literal source')
  expect(harness.snapshot()).toContain('**still literal source**')
  harness.send('loadDocument', { markdown: 'cleanup' })
})

it('keeps native pasteText Markdown punctuation literal in visual mode', async () => {
  const harness = await createHarness()

  harness.send('command', { command: 'pasteText', text: '# plain text' }, 'plain-text')

  // 粘贴为纯文本现在回传 outcome（对齐宿主 commandResult 契约），插入语义不变：字面文本
  expect(harness.messages.find((message) => message.requestId === 'plain-text')?.payload)
    .toEqual({ success: true, outcome: 'plainText' })
  expect(harness.editorDom().querySelector('h1')).toBeNull()
  expect(harness.editorDom().querySelector('p')?.textContent).toBe('# plain text')
})

it('keeps an unsaved restored buffer dirty after editing and undoing back to that buffer', async () => {
  const h = await createHarness()
  h.send('loadDocument', { markdown: 'AB', savedMarkdown: 'A', initialDirty: true })
  h.send('command', { command: 'selectAll' })
  h.send('command', { command: 'pasteText', text: 'ABX' })
  h.send('command', { command: 'undo' })
  expect(h.snapshot()).toBe('AB')
  expect(h.messages.filter(m => m.type === 'dirtyChanged').at(-1)?.payload).toEqual({ dirty: true })
  h.send('requestSnapshot', undefined, 'baseline')
  expect(h.messages.find(m => m.requestId === 'baseline')?.payload).toMatchObject({ savedMarkdown: 'A' })
})

it('restores the source mode of a reactivated Markdown tab', async () => {
  const h = await createHarness()
  h.send('loadDocument', { markdown: '**source**', sourceMode: true })
  expect(document.querySelector<HTMLElement>('#source-editor')!.hidden).toBe(false)
  h.send('requestSnapshot', undefined, 'source-state')
  expect(h.messages.find(m => m.requestId === 'source-state')?.payload).toMatchObject({ sourceMode: true })
})

it('opens a selected readonly link through the host without modifying the document', async () => {
  const h = await createHarness()
  h.send('loadDocument', { markdown: '[example](https://example.com)', readOnly: true, visualSelection: { from: 2, to: 5 } })
  const before = h.snapshot()
  h.send('command', { command: 'openLink', text: 'https://example.com' })
  expect(h.messages.filter(m => m.type === 'openLink').at(-1)?.payload).toEqual({ url: 'https://example.com' })
  expect(h.snapshot()).toBe(before)
})

it('keeps a restored buffer with unknown saved contents dirty until an explicit save', async () => {
  const h = await createHarness()
  h.send('loadDocument', { markdown: 'unsaved', initialDirty: true })
  h.send('command', { command: 'selectAll' })
  h.send('command', { command: 'pasteText', text: 'edited' })
  h.send('command', { command: 'undo' })
  expect(h.snapshot()).toBe('unsaved')
  expect(h.messages.filter(m => m.type === 'dirtyChanged').at(-1)?.payload).toEqual({ dirty: true })
  h.send('markSaved', { markdown: h.snapshot() })
  expect(h.messages.filter(m => m.type === 'dirtyChanged').at(-1)?.payload).toEqual({ dirty: false })
})

it('retains an HTML-only native clipboard fallback', async () => {
  const harness = await createHarness()
  harness.send('command', {
    command: 'pasteClipboard',
    html: '<p><strong>HTML only</strong></p>',
  }, 'html-only')

  expect(harness.messages.find((message) => message.requestId === 'html-only')?.payload)
    .toEqual({ success: true, outcome: 'formatted' })
  expect(harness.editorDom().querySelector('strong')?.textContent).toBe('HTML only')
})

it('keeps the selected heading across mode changes even when the caret is elsewhere', async () => {
  const harness = await createHarness('# Start\n\n## Duplicate\n\n**Text**\n\n## Duplicate\n\nEnd')
  function current() {
    const headings = harness.messages.filter(m => m.type === 'outlineChanged').at(-1)!.payload as {
      headings: { position: number; text: string }[]
    }
    const selected = harness.messages.filter(m => m.type === 'outlineSelectionChanged').at(-1)!.payload as {
      position: number
    }
    return { headings: headings.headings, selected: selected.position }
  }
  const target = current().headings[2]!
  harness.send('command', { command: 'scrollToPosition', text: target.position + '\tDuplicate' })
  expect(current().selected).toBe(target.position)
  harness.send('command', { command: 'toggleSourceMode' })
  const source = current()
  expect(source.headings[2]!.position).not.toBe(target.position)
  expect(source.selected).toBe(source.headings[2]!.position)
  harness.send('command', { command: 'toggleSourceMode' })
  expect(current().selected).toBe(target.position)
  expect(harness.editorDom().querySelectorAll('h2')[1]!.classList.contains('markleaf-outline-highlight')).toBe(true)
})

it('keeps Python highlighting across visual editor replacements and honors changes in source mode', async () => {
  const markdown = '```python\ndef example():\n    return 42\n```'
  const harness = await createHarness(markdown)
  const toggle = () => harness.send('command', { command: 'toggleSourceMode' })
  const highlight = (text: string) => harness.send('command', { command: 'setCodeHighlightVisible', text })
  const keyword = () => harness.editorDom().querySelector('.ml-code-keyword')?.textContent
  highlight('1')
  expect(keyword()).toBe('def')
  for (let i = 0; i < 3; i++) {
    toggle()
    toggle()
    expect(keyword()).toBe('def')
  }
  toggle()
  highlight('0')
  toggle()
  expect(keyword()).toBeUndefined()
  toggle()
  highlight('1')
  toggle()
  expect(keyword()).toBe('def')
  harness.send('loadDocument', { markdown })
  expect(keyword()).toBe('def')
})
