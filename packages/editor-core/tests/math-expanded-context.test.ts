import { afterEach, describe, expect, it, vi } from 'vitest'
import { NodeSelection } from '@tiptap/pm/state'
import { createEditor, expandSourceEditor, setMarkdownEditingSettings } from '../src/index'

const cleanup: Array<() => void> = []
function setup(markdown: string) {
  document.body.innerHTML = '<main id="editor"></main><footer><span id="count"></span></footer>'
  const mount = document.querySelector<HTMLElement>('#editor')!
  const contextMenu = vi.fn()
  const editor = createEditor(mount, markdown, false, {
    externalHistory: true,
    themedVisualSelection: true,
    sourceContextMenu: contextMenu,
  })
  editor.view.setProps({ handleScrollToSelection: () => true })
  cleanup.push(() => editor.destroy())
  return { editor, mount, contextMenu }
}
afterEach(() => {
  cleanup.reverse().splice(0).forEach(dispose => dispose())
  setMarkdownEditingSettings({})
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

describe('formula expanded source context menu', () => {
  it('fires the source context menu without corrupting the formula document node', () => {
    const { editor, contextMenu } = setup('before $T(n) = T(2n)$ after')
    const position = 1 + 'before '.length
    const formula = editor.state.doc.nodeAt(position)
    expect(formula?.type.name).toBe('mathInline')
    expect(formula?.textContent).toBe('T(n) = T(2n)')
    editor.commands.setNodeSelection(position)
    expect(expandSourceEditor(editor, position, 'mathInline')).toBe(true)

    const source = document.querySelector<HTMLElement>('.markleaf-expanded-source-editor')!
    expect(source).not.toBeNull()
    // 右键浮层源码：与用户报障一致的交互序列（右键 mousedown → contextmenu）。
    source.dispatchEvent(new MouseEvent('mousedown', { button: 2, bubbles: true, cancelable: true }))
    source.dispatchEvent(new MouseEvent('contextmenu', { button: 2, bubbles: true, cancelable: true }))

    expect(contextMenu).toHaveBeenCalledTimes(1)
    expect(contextMenu.mock.calls[0]?.[0]).toMatchObject({ clientX: 0, clientY: 0 })

    const after = editor.state.doc.nodeAt(position)
    expect(after?.type.name).toBe('mathInline')
    expect(after?.textContent).toBe('T(n) = T(2n)')
  })

  it('opens the source menu on a double tap and leaves long-press to the system on Android', () => {
    document.documentElement.classList.add('markleaf-host-android')
    try {
      const { editor, contextMenu } = setup('before $T(n) = T(2n)$ after')
      const position = 1 + 'before '.length
      editor.commands.setNodeSelection(position)
      expect(expandSourceEditor(editor, position, 'mathInline')).toBe(true)
      const source = document.querySelector<HTMLElement>('.markleaf-expanded-source-editor')!

      // 触屏长按: 系统接管文本选择,源码区不拦截 contextmenu。
      const longPress = new MouseEvent('contextmenu', { button: 2, bubbles: true, cancelable: true })
      source.dispatchEvent(longPress)
      expect(longPress.defaultPrevented).toBe(false)
      expect(contextMenu).not.toHaveBeenCalled()

      // 双击: 打开菜单。
      source.dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }))
      expect(contextMenu).toHaveBeenCalledTimes(1)
    } finally {
      document.documentElement.classList.remove('markleaf-host-android')
    }
  })

  it('reports the DOM selection inside the source editor for the touch toolbar', () => {
    const selectionChanges = vi.fn()
    document.body.innerHTML = '<main id="editor"></main><footer><span id="count"></span></footer>'
    const mount = document.querySelector<HTMLElement>('#editor')!
    const editor = createEditor(mount, 'before $T(n) = T(2n)$ after', false, {
      externalHistory: true,
      sourceContextMenu: vi.fn(),
      sourceSelectionChange: selectionChanges,
    })
    editor.view.setProps({ handleScrollToSelection: () => true })
    cleanup.push(() => editor.destroy())

    const position = 1 + 'before '.length
    editor.commands.setNodeSelection(position)
    expect(expandSourceEditor(editor, position, 'mathInline')).toBe(true)
    const source = document.querySelector<HTMLElement>('.markleaf-expanded-source-editor')!
    const text = source.firstChild as Text
    expect(text.textContent).toBe('T(n) = T(2n)')

    // 选中源码区里的片段: 回调应带上选区矩形。
    const range = document.createRange()
    range.setStart(text, 1)
    range.setEnd(text, 4)
    const selection = window.getSelection()!
    selection.removeAllRanges()
    selection.addRange(range)
    document.dispatchEvent(new Event('selectionchange'))

    expect(selectionChanges).toHaveBeenCalled()
    const last = selectionChanges.mock.calls.at(-1)![0]
    expect(last.hasSelection).toBe(true)
    expect(last.rect).toMatchObject({ x: expect.any(Number), y: expect.any(Number) })
    expect(last.rect.w).toBeGreaterThan(0)

    // 选区塌缩后不再上报矩形。
    selection.removeAllRanges()
    document.dispatchEvent(new Event('selectionchange'))
    expect(selectionChanges.mock.calls.at(-1)![0]).toMatchObject({ rect: null, hasSelection: false })
  })
})
