import '@markleaf/editor-core/styles.css'
import '../../../../packages/styles/base.css'
import '../../../../packages/styles/minimal.css'
import './vscode.css'
import {
  collapseSourceEditor, createEditor, executeEditorCommand, getEditorCommandPresentation, selectEditorContextAt,
  getMarkdown, pendingCodeFormats, getFootnoteLabels, getEditorCommandState, exportEditorSelection, pasteMarkdownTextWithResult, pasteClipboardContentWithResult, setCodeBlockControlHandlers,
  setImageResourceResolver, updateEditorMarkdown,
  exportSelectedMermaidImage, normalizeContextMenuCaretPosition, rerenderMermaidElements,
} from '@markleaf/editor-core'
import { chromeLabel, isChromeLabel } from './vscode-chrome-strings'
import { vscodePasteStatus } from './vscode-paste-status'
import { createExportDialog } from './vscode-export-dialog'
import { monitorRendering, largeDocument } from './vscode-loading'
import { exportStrings } from './vscode-export-strings'
import { createFindBar } from './vscode-find'
import { headingLines } from './vscode-heading-lines'
import { createReadingView } from './vscode-reading'
import { defaultSettings, type MarkLeafSettings } from './vscode-settings'
import { applyPlainSourceEdit, sourceForPlainEdit } from './vscode-plain-blocks'
import { initialSnapshot, TextDocumentSync } from './vscode-sync'
import { createEditorInteractions } from '@markleaf/editor-core'
import { formatActions, formatCommandsWithInput, isFormatCommand, resolveShortcuts, shortcutLabel, type ShortcutSettings } from './vscode-shortcuts'
import { bindFormatShortcuts } from './vscode-shortcut-keys'
import { createShortcutDialog } from './vscode-shortcut-dialog'
import type { ActionContext, ExtensionMessage, HostAction, ImageUpload, WebviewFocus, WebviewMessage } from './vscode-protocol'

declare function acquireVsCodeApi(): {
  postMessage(message: WebviewMessage): void
  getState(): { mode?: 'read' | 'edit'; scrollTop?: number } | undefined
  setState(state: { mode: 'read' | 'edit'; scrollTop: number }): void
}

function localizeChrome(language: string): void {
  document.documentElement.lang = language
  for (const el of document.querySelectorAll<HTMLElement>('[data-ui], #toolbar [data-action], #toolbar [data-command]')) {
    const key = el.dataset.ui || el.dataset.command || el.dataset.action || ''
    if (!isChromeLabel(key)) continue
    const label = chromeLabel(key, language)
    if (el.dataset.uiIcon !== undefined) { el.title = label; el.setAttribute('aria-label', label) }
    else el.textContent = label
  }
}

function connect() {
  let api: ReturnType<typeof acquireVsCodeApi> | undefined
  window.dispatchEvent(new CustomEvent('markleaf-connect', { detail: (value: ReturnType<typeof acquireVsCodeApi>) => { api = value } }))
  return api ?? acquireVsCodeApi()
}
const vscode = connect()
const post = (message: WebviewMessage): void => vscode.postMessage(message)
const mount = document.querySelector<HTMLElement>('#editor')!
const rendering = monitorRendering(mount)
const modeButton = document.querySelector<HTMLButtonElement>('#mode')!
const status = document.querySelector<HTMLElement>('#sync-status')!
const count = document.querySelector<HTMLElement>('#word-count')!
const notice = document.querySelector<HTMLElement>('#notice')!
const noticeText = document.querySelector<HTMLElement>('#notice-text')!
const recover = document.querySelector<HTMLButtonElement>('#recover')!
const initialState = vscode.getState()
let mode = initialState?.mode ?? 'edit'
let interactions: ReturnType<typeof createEditorInteractions> | undefined
let writable = false
let suppressUpdate = false
let editor: ReturnType<typeof createEditor> | undefined
let documentEncoding: string | undefined
let renderSource = ''
let lastDocument: NonNullable<typeof editor>['state']['doc'] | undefined
type PendingAction = { action: HostAction; command?: string; state?: ReturnType<typeof createEditor>['state']; context?: ActionContext; files?: ImageUpload[]; loading?: boolean }
const pendingActions: PendingAction[] = []
let reading: ReturnType<typeof createReadingView> | undefined
let findBar: ReturnType<typeof createFindBar> | undefined
let settings: MarkLeafSettings = { ...defaultSettings }
let customCss = ''
let language = 'zh-Hans'
let actionInFlight = false
let actionState: ReturnType<typeof createEditor>['state'] | undefined
let editingReported: boolean | undefined
let draftRequested = false
let draftOpened = false
let noticeError = ''
let pasteResult: ReturnType<typeof pasteClipboardContentWithResult> | undefined
let renderingFailed = false
let disposed = false
let reportedFocus: WebviewFocus | undefined
const mac = /Mac/i.test(navigator.platform)
let shortcuts = resolveShortcuts({}, mac)
let unbindShortcuts: (() => void) | undefined
const shortcutDialog = createShortcutDialog(mac, post, () => { editor?.view.focus(); updateFocus() })
const exportDialog = createExportDialog(post, updateFocus)
const fileReaders = new Set<FileReader>()
const imageUrls = new Map<string, string>()
const requestedImages = new Set<string>()
const pendingImages = new Set<string>()
const waitingImages = new Map<string, Set<HTMLImageElement>>()

let pruneTimer: ReturnType<typeof setTimeout> | undefined
function pruneImages() {
  clearTimeout(pruneTimer)
  if (!imageUrls.size) return
  pruneTimer = setTimeout(() => {
    const used = new Set([...mount.querySelectorAll<HTMLImageElement>('img[data-markleaf-path]')].map(image => image.dataset.markleafPath))
    const paths = [...imageUrls.keys()].filter(path => !used.has(path))
    for (const path of paths) imageUrls.delete(path)
    if (paths.length) post({ type: 'releaseImages', paths })
  }, 1200)
}

function imageUrl(path: string): string {
  if (/^https?:\/\//i.test(path)) return path
  const cached = imageUrls.get(path)
  if (cached !== undefined) return cached
  if (path && !requestedImages.has(path)) {
    requestedImages.add(path)
    if (!pendingImages.size) queueMicrotask(() => {
      if (!disposed) post({ type: 'resolveImages', paths: [...pendingImages] })
      pendingImages.clear()
    })
    pendingImages.add(path)
  }
  return ''
}
setImageResourceResolver({
  resolve: imageUrl,
  onPendingImage(path, image) {
    if (imageUrls.has(path)) return
    const waiting = waitingImages.get(path) ?? new Set<HTMLImageElement>()
    waiting.add(image)
    waitingImages.set(path, waiting)
  },
})
setCodeBlockControlHandlers({
  copyCode: text => post({ type: 'copy', text }),
  editLanguage: position => {
    if (!editor?.isEditable) return
    editor.commands.setTextSelection(position + 1)
    action('codeLanguage')
  },
})

function updateEncodingLabel(): void {
  const button = document.querySelector<HTMLButtonElement>('footer [data-action="changeEncoding"]')
  if (!button) return
  const names: Record<string, string> = { utf8: 'UTF-8', utf8bom: 'UTF-8 BOM', utf16le: 'UTF-16 LE', utf16be: 'UTF-16 BE' }
  button.title = chromeLabel('changeEncoding', language)
  button.textContent = documentEncoding ? names[documentEncoding] ?? documentEncoding.toUpperCase() : button.title
}

function canEditDocument(): boolean {
  return writable && mode === 'edit' && !sync.conflict && !renderingFailed
}

const navigationRequests = new Set<number>()
const sync = new TextDocumentSync({
  post(message) {
    if (message.type === 'flushed' && navigationRequests.delete(message.requestId) && message.success && editor) {
      const position = reading?.visibleJump()
      if (position !== undefined) message.headingLine = headingLines(editor, renderSource).find(h => h.position === position)?.line
    }
    post(message)
  },
  render(document) {
    let restoreScroll: number | undefined
    writable = document.writable
    documentEncoding = document.encoding
    updateEncodingLabel()
    const eol = window.document.querySelector<HTMLButtonElement>('footer [data-action="changeEol"]')
    if (eol) eol.textContent = document.eol === '\r\n' ? 'CRLF' : 'LF'
    suppressUpdate = true
    try {
      if (editor) {
        interactions?.cancel()
        collapseSourceEditor(editor)
        if (!applyPlainSourceEdit(editor, renderSource, document.markdown)) {
          restoreScroll = window.scrollY
          updateEditorMarkdown(editor, document.markdown)
        }
        reading?.rebuildOutline()
      } else {
        restoreScroll = initialState?.scrollTop ?? 0
        editor = createEditor(mount, document.markdown, !canEditDocument(), {
          externalHistory: true,
          codeHighlightVisible: settings.showCodeHighlight,
          handlePaste(event) {
            if (!editor?.isEditable) return false
            const files = Array.from(event.clipboardData?.files ?? []).filter(file => file.type.startsWith('image/'))
            if (files.length) { void importImageFiles(files); return true }
            const text = event.clipboardData?.getData('text/plain') ?? ''
            const html = event.clipboardData?.getData('text/html') ?? ''
            // Synthetic paste events used by the shared HTML/text fallback have
            // no clipboard payload and must reach ProseMirror without recursion.
            if (!text && !html) return false
            pasteContent(text, html)
            return true
          },
        })
        editor.on('update', ({ transaction }) => {
          if (!suppressUpdate && canEditDocument() && editor?.isEditable && transaction.docChanged) {
            pasteResult = undefined
            renderSource = sourceForPlainEdit(editor!, transaction, renderSource) ?? getMarkdown(editor!)
            lastDocument = editor!.state.doc
            pruneImages()
            if (window.document.getElementById('resource-status')?.textContent) rendering.refresh()
            sync.change(renderSource)
          }
        })
        editor.on('selectionUpdate', updateToolbar)
        unbindShortcuts = bindFormatShortcuts(editor.view.dom, {
          mac, enabled: () => !!editor?.isEditable && !sync.conflict && !renderingFailed && !actionInFlight && !shortcutDialog.isOpen && !exportDialog.isOpen,
          shortcuts: () => shortcuts, run: id => runFormatCommand(id, true),
        })
        interactions = createEditorInteractions({ mount, deferBlockHandleLayout: true, getEditor: () => editor!, enabled: () => !!editor?.isEditable, onMenu: () => action('block'), label: '当前段落操作', onStateChanged: updateToolbar,
          links: { primaryModifier: mac ? 'meta' : 'ctrl', openLink: href => post({ type: 'openLink', href }),
            topInset: () => chrome.getBoundingClientRect().bottom } })
        findBar = createFindBar(editor, window.document.querySelector<HTMLElement>('#toolbar')!)
        reading = createReadingView(editor, mount, count)
        reading.apply(settings, customCss, language)
      }
      findBar?.refresh()
      mount.setAttribute('aria-busy', 'false')
      renderingFailed = false
      noticeError = ''
      pasteResult = undefined
      if (restoreScroll !== undefined) {
        const top = restoreScroll
        requestAnimationFrame(() => window.scrollTo(0, top))
      }
      lastDocument = editor.state.doc
      pruneImages()
      rendering.refresh()
      window.dispatchEvent(new Event('markleaf-loaded'))
      renderSource = document.markdown
      return renderSource
    } finally { suppressUpdate = false }
  },
  status: updateStatus,
})

function updateStatus(): void {
    if (!editor) return
    const editable = canEditDocument()
    if (editingReported !== editable) {
      editingReported = editable
      post({ type: 'editing', enabled: editable })
    }
    if (!sync.conflict) draftRequested = draftOpened = false
    else if (!draftRequested) {
      draftRequested = true
      post({ type: 'preserveDraft', markdown: sync.markdown })
    }
    if (editor.isEditable !== editable) {
      if (!editable) collapseSourceEditor(editor)
      editor.setEditable(editable, false)
    }
    mount.dataset.readOnly = String(!editable)
    mount.dataset.vscodeContext = JSON.stringify({ markleafCanEdit: editable })
    modeButton.textContent = chromeLabel(mode === 'read' ? 'edit' : 'read', language)
    modeButton.setAttribute('aria-pressed', String(mode === 'read'))
    modeButton.disabled = !writable || !!sync.conflict || renderingFailed
    for (const button of document.querySelectorAll<HTMLButtonElement>('[data-edit]')) button.disabled = !editable
    noticeText.textContent = draftOpened && sync.conflict ? chromeLabel('draftOpened', language) : sync.conflict ?? noticeError
    notice.hidden = !noticeText.textContent
    recover.hidden = !sync.conflict
    status.textContent = chromeLabel(renderingFailed ? 'failed' : sync.conflict ? 'conflict' : sync.pending ? 'syncing' : !writable ? 'readonly' : mode === 'read' ? 'readMode' : 'synced', language)
    if (pasteResult && !renderingFailed && !sync.conflict && writable && mode === 'edit') {
      status.textContent += ` · ${vscodePasteStatus(pasteResult, language)}`
    }
    reading?.update()
    findBar?.update()
    updateToolbar()
    runNextAction()
  }

function updateToolbar(): void {
  if (!editor) return
  interactions?.update()
  const state = getEditorCommandPresentation(editor, { readOnly: !editor.isEditable }, interactions?.state())
  for (const button of document.querySelectorAll<HTMLButtonElement>('[data-command]')) {
    const action = state.actions[button.dataset.command!]
    if (!action) continue
    button.disabled = !action.enabled
    button.setAttribute('aria-pressed', String(action.checked))
  }
  const imageButton = document.querySelector<HTMLButtonElement>('[data-action="image"]')
  if (imageButton) imageButton.disabled = !state.actions.saveImageAs?.enabled
  for (const [actionName, value] of [['toggleOutline', settings.showOutline], ['toggleFocus', settings.focusMode], ['toggleTypewriter', settings.typewriterMode]]) {
    document.querySelector(`[data-action="${actionName}"]`)?.setAttribute('aria-pressed', String(value))
  }
  const diagram = state.actions.saveMermaidAs?.enabled === true
  for (const button of document.querySelectorAll<HTMLButtonElement>('[data-action^="saveMermaid"]')) button.disabled = !diagram
  mount.dataset.vscodeContext = JSON.stringify({ markleafCanEdit: editor.isEditable, markleafImage: state.imageSelected,
    markleafDiagram: diagram, markleafTable: state.actions.fitTableContents?.enabled === true })
}

function showError(message: string): void {
  noticeError = message
  noticeText.textContent = message
  notice.hidden = !message
}

function pasteContent(text: string, html = ''): void {
  if (!editor?.isEditable || sync.conflict) return
  try {
    pasteResult = html
      ? pasteClipboardContentWithResult(editor, text, html)
      : pasteMarkdownTextWithResult(editor, text)
  } catch (error) {
    pasteResult = { success: false, outcome: 'failed', error: error instanceof Error ? error.message : String(error) }
  }
  updateStatus()
}

function action(action: HostAction, formatCommand?: string): void {
  if (action === 'shortcuts') { closeToolbarMenus(); shortcutDialog.open(); updateFocus(); return }
  if (!editor) return
  if (shortcutDialog.isOpen || exportDialog.isOpen) return
  if (action === 'saveMermaidSvg' || action === 'saveMermaidPng') {
    const format = action === 'saveMermaidSvg' ? 'svg' : 'png'
    void exportSelectedMermaidImage(editor, format).then(image => post({ type: 'saveDiagram', format, base64: image.base64 }),
      error => showError(error instanceof Error ? error.message : String(error)))
    return
  }
  if (action === 'find' || action === 'replace') { findBar?.open(action === 'replace'); return }
  if (action === 'toggleRead') { modeButton.click(); return }
  const toggles = { toggleOutline: 'showOutline', toggleFocus: 'focusMode', toggleTypewriter: 'typewriterMode' } as const
  if (action in toggles) {
    const key = toggles[action as keyof typeof toggles]
    post({ type: 'updateSetting', key, value: !settings[key] })
    return
  }
  if (['zoomIn', 'zoomOut', 'zoomReset'].includes(action)) {
    post({ type: 'updateSetting', key: 'zoom', value: action === 'zoomReset' ? 100 : Math.max(50, Math.min(200, settings.zoom + (action === 'zoomIn' ? 10 : -10))) })
    return
  }
  if (['copyMarkdown', 'copyPlainText', 'copyHtml'].includes(action)) {
    const selection = exportEditorSelection(editor)
    if (!getEditorCommandState(editor).hasSelection) { showError('请先选择要复制的内容。'); return }
    post({ type: 'copy', text: action === 'copyMarkdown' ? selection.markdown : action === 'copyHtml' ? selection.html : selection.text })
    return
  }
  if (sync.conflict) return
  const target = ['format', 'block', 'formatCommand', 'insertLink', 'insertImage', 'insertImageUrl', 'image', 'pastePlainText', 'codeLanguage'].includes(action)
  if (target && !editor.isEditable && action !== 'image') return
  pendingActions.push({ action, ...(formatCommand ? { command: formatCommand } : {}), ...(target ? { state: editor.state, context: actionContext() } : {}) })
  runNextAction()
}

const waitingFlushes = new Set<number>()
function flushWhenSettled(requestId: number): void {
  const formatting = editor ? pendingCodeFormats(editor) : []
  if (formatting.length) {
    void Promise.allSettled(formatting).then(() => { if (!disposed) flushWhenSettled(requestId) })
  } else if (!sync.conflict && (actionState || pendingActions.some(item => item.state))) {
    waitingFlushes.add(requestId)
  } else sync.flush(requestId)
}

function runNextAction(): void {
  if (waitingFlushes.size && (sync.conflict || (!actionState && !pendingActions.some(item => item.state)))) {
    const requests = [...waitingFlushes]
    waitingFlushes.clear()
    for (const id of requests) flushWhenSettled(id)
  }
  if (disposed || sync.pending || sync.conflict || actionInFlight || pendingActions[0]?.loading) return
  const pending = pendingActions.shift()
  if (!pending) return
  if (pending.state && !editor?.isEditable && pending.action !== 'image') {
    showError('当前文档不可编辑，请切换到编辑模式后重试。')
    runNextAction()
    return
  }
  if (pending.state && pending.state.doc !== editor?.state.doc) {
    showError('选择操作期间文档已改变，请重新选择文本后再执行。')
    runNextAction()
    return
  }
  actionInFlight = true
  actionState = pending.state
  post({ type: 'action', action: pending.action, ...(pending.command ? { command: pending.command } : {}), ...(pending.context ? { context: pending.context } : {}), ...(pending.files ? { files: pending.files } : {}) })
}

function runFormatCommand(id: string, fromShortcut = false): void {
  if (!isFormatCommand(id) || !editor?.isEditable || actionInFlight || shortcutDialog.isOpen || exportDialog.isOpen) return
  // Keep Tiptap's heading-key behavior: pressing the same heading key again
  // returns to a paragraph. Menu commands continue to set the requested level.
  if (fromShortcut && /^setHeading[1-6]$/.test(id) && editor.isActive('heading', { level: Number(id.at(-1)) })) command('setParagraph')
  else if (formatCommandsWithInput.has(id)) action('formatCommand', id)
  else command(id)
}

function updateShortcuts(next: ShortcutSettings): void {
  shortcuts = resolveShortcuts(next.overrides, mac)
  shortcutDialog.update(next)
  for (const button of document.querySelectorAll<HTMLButtonElement>('#toolbar [data-command]')) {
    const id = button.dataset.command!
    const label = formatActions.find(action => action.command === id)?.label ?? button.textContent ?? id
    button.dataset.shortcutTitle ??= button.title.replace(/\s*\(Ctrl\/Cmd[^)]*\)/g, '') || label
    const key = shortcutLabel(shortcuts.bindings[id] ?? '', mac)
    button.title = `${button.dataset.shortcutTitle}${shortcuts.errors[id] ? '（快捷键配置无效）' : key ? ` (${key})` : '（未绑定快捷键）'}`
  }
}

async function importImageFiles(files: File[]): Promise<void> {
  if (!editor?.isEditable || sync.conflict) return
  const state = editor.state
  // Reserve the operation's place before reading bytes so a later source or
  // save command cannot overtake the paste/drop operation.
  const pending: PendingAction = { action: 'importImages', state, loading: true }
  pendingActions.push(pending)
  try {
    const uploads: ImageUpload[] = []
    for (const file of files) {
      if (file.size > 16 * 1024 * 1024) throw new Error('单张图片不能超过 16 MiB。')
      const data = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader()
        fileReaders.add(reader)
        reader.onloadend = () => fileReaders.delete(reader)
        reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '')
        reader.onerror = () => reject(reader.error ?? new Error('读取图片失败'))
        reader.onabort = () => reject(new Error('图片读取已取消'))
        reader.readAsDataURL(file)
      })
      const extension = file.type.split('/')[1]?.replace('svg+xml', 'svg') || 'png'
      uploads.push({ name: /\.[a-z0-9]+$/i.test(file.name) ? file.name : `${file.name || 'image'}.${extension}`, data })
    }
    pending.files = uploads
    pending.loading = false
    runNextAction()
  } catch (error) {
    const index = pendingActions.indexOf(pending)
    if (index >= 0) pendingActions.splice(index, 1)
    if (!disposed) { showError(error instanceof Error ? error.message : String(error)); runNextAction() }
  }
}

function actionContext(): ActionContext {
  if (!editor) return {}
  return { editable: editor.isEditable, ...getEditorCommandPresentation(editor, { readOnly: !editor.isEditable }, interactions?.state()),
    imageSource: String(editor.getAttributes('image').src ?? ''),
    linkHref: String(editor.getAttributes('link').href ?? ''), footnoteLabels: getFootnoteLabels(editor) }
}

function command(command: string, text?: string, fromHost = false): void {
  if (!editor?.isEditable || sync.conflict) {
    if (command === 'insertImages') showError(`图片已保存，但当前文档不可编辑。图片路径：${text ?? ''}`)
    return
  }
  if (fromHost && actionState) {
    if (editor.state.doc !== actionState.doc) {
      noticeError = '选择操作期间文档已改变，请重新选择文本后再执行。' + (command === 'insertImages' ? ` 已保存的图片路径：${text ?? ''}` : '')
      noticeText.textContent = noticeError
      notice.hidden = false
      return
    }
    editor.view.dispatch(editor.state.tr.setSelection(actionState.selection))
  }
  if (command === 'copyCodeBlock') {
    post({ type: 'copy', text: getEditorCommandState(editor).codeBlockText ?? '' })
    return
  }
  let success: boolean | undefined
  if (command === 'pastePlainText') {
    if (!text) { showError('剪贴板中没有文本。'); return }
    // Windows discards the clipboard's rich format here, then parses Markdown
    // in the visual editor. The VS Code source editor owns literal source edits.
    pasteContent(text)
    return
  } else success = command === 'formatPainter' ? interactions?.togglePainter() : executeEditorCommand(editor, command, text)
  if (!success) {
    noticeError = '此操作不适用于当前选区。请将光标放入目标段落或表格后重试。'
    noticeText.textContent = noticeError
    notice.hidden = false
  } else {
    noticeError = ''
    notice.hidden = true
  }
}

const toolbar = document.querySelector<HTMLElement>('#toolbar')!
const chrome = document.querySelector<HTMLElement>('#editor-chrome')!
const footer = document.querySelector<HTMLElement>('#app > footer')!
function positionToolbarMenus(): void {
  for (const menu of toolbar.querySelectorAll<HTMLDetailsElement>('details[open]')) {
    const anchor = menu.querySelector('summary')!.getBoundingClientRect()
    const content = menu.querySelector<HTMLElement>('.menu-content')!
    const width = content.getBoundingClientRect().width
    const top = anchor.bottom + 4
    content.style.left = `${Math.max(8, Math.min(anchor.right - width, window.innerWidth - width - 8))}px`
    content.style.top = `${top}px`
    content.style.maxHeight = `${Math.max(0, window.innerHeight - top - footer.getBoundingClientRect().height - 8)}px`
  }
}
function updateChromeLayout(): void {
  document.documentElement.style.setProperty('--ml-chrome-height', `${chrome.getBoundingClientRect().height}px`)
  document.documentElement.style.setProperty('--ml-status-height', `${footer.getBoundingClientRect().height}px`)
  positionToolbarMenus()
}
const chromeResize = new ResizeObserver(updateChromeLayout)
chromeResize.observe(chrome)
chromeResize.observe(footer)
window.addEventListener('resize', positionToolbarMenus)
updateChromeLayout()
function closeToolbarMenus(except?: Element | null): void {
  toolbar.querySelectorAll<HTMLDetailsElement>('details[open]').forEach(menu => {
    if (menu !== except) menu.open = false
  })
}
document.addEventListener('pointerdown', event => {
  closeToolbarMenus(event.target instanceof Element ? event.target.closest('#toolbar details') : null)
}, true)
toolbar.addEventListener('toggle', event => {
  if (event.target instanceof HTMLDetailsElement && event.target.open) {
    closeToolbarMenus(event.target)
    positionToolbarMenus()
  }
}, true)
document.addEventListener('keydown', event => {
  if (event.key !== 'Escape' || event.isComposing) return
  const open = toolbar.querySelector<HTMLDetailsElement>('details[open]')
  if (!open) return
  closeToolbarMenus()
  open.querySelector('summary')?.focus()
  event.preventDefault()
  event.stopPropagation()
}, true)
window.addEventListener('blur', () => closeToolbarMenus())
toolbar.addEventListener('mousedown', event => {
  if ((event.target as Element).closest('button')) event.preventDefault()
})
toolbar.addEventListener('click', event => {
  const summary = (event.target as Element).closest('summary')
  if (summary) { closeToolbarMenus(summary.parentElement); updateToolbar() }
  const button = (event.target as Element).closest<HTMLButtonElement>('button')
  if (!button || button.disabled) return
  if (button.dataset.command) command(button.dataset.command)
  if (button.dataset.action) action(button.dataset.action as HostAction)
  button.closest('details')?.removeAttribute('open')
})
document.querySelector('footer')?.addEventListener('click', event => {
  const button = (event.target as Element).closest<HTMLButtonElement>('button[data-action]')
  if (button && !button.disabled) action(button.dataset.action as HostAction)
})
modeButton.addEventListener('click', () => {
  if (!editor || sync.pending || sync.conflict) return
  collapseSourceEditor(editor)
  mode = mode === 'read' ? 'edit' : 'read'
  vscode.setState({ mode, scrollTop: window.scrollY })
  interactions?.cancel()
  updateStatus()
})
recover.addEventListener('click', () => {
  recover.disabled = true
  post({ type: 'recoverDraft', markdown: sync.markdown })
})

// Capture before Tiptap and the formula/Mermaid source controls can use their
// local history. Composition is submitted as one committed edit.
window.addEventListener('keydown', event => {
  if (shortcutDialog.contains(event.target)) return
  const primary = /Mac/i.test(navigator.platform) ? event.metaKey : event.ctrlKey
  if (!primary || event.altKey || event.isComposing) return
  const key = event.key.toLowerCase()
  // Find/replace and view switching are dispatched by VS Code, so user
  // keybinding changes apply without hardcoded shortcuts intercepting them.
  // Search inputs keep their own text undo; document history belongs to VS Code.
  if (event.target instanceof Element && event.target.closest('#find-bar')) return
  const requested = key === 's' && !event.shiftKey ? 'save'
    : key === 'z' ? (event.shiftKey ? 'redo' : 'undo') : key === 'y' ? 'redo' : undefined
  if (!requested) return
  event.preventDefault()
  event.stopImmediatePropagation()
  action(requested)
}, true)
document.addEventListener('keydown', event => {
  // Keep shortcuts already handled by Tiptap or a source input inside the
  // webview. VS Code otherwise forwards them even after preventDefault().
  if (event.defaultPrevented) event.stopPropagation()
})

function reportFocus(target: WebviewFocus): void {
  if (disposed || target === reportedFocus) return
  reportedFocus = target
  post({ type: 'focus', target })
}
function updateFocus(): void {
  reportFocus(!document.hasFocus() || shortcutDialog.isOpen || exportDialog.isOpen ? null
    : document.activeElement?.closest('input, textarea, select, .markleaf-expanded-source') ? 'input' : 'document')
}
window.addEventListener('focus', updateFocus)
window.addEventListener('blur', () => reportFocus(null))
document.addEventListener('focusin', updateFocus)
document.addEventListener('focusout', () => queueMicrotask(updateFocus))
function editorInputTarget(target: EventTarget | null): boolean {
  return target instanceof Element && (mount.contains(target) || !!target.closest('.markleaf-expanded-source'))
}
let composition = 0
document.addEventListener('compositionstart', event => {
  if (editorInputTarget(event.target)) {
    composition++
    sync.setComposing(true)
  }
}, true)
document.addEventListener('compositionend', event => {
  if (!editorInputTarget(event.target)) return
  const current = composition
  // Let ProseMirror and expanded formula source inputs commit their final DOM.
  setTimeout(() => {
    if (disposed || current !== composition) return
    if (editor?.isEditable && canEditDocument() && !suppressUpdate && editor.state.doc !== lastDocument) {
      lastDocument = editor.state.doc
      renderSource = getMarkdown(editor)
      sync.change(renderSource)
    }
    sync.setComposing(false)
  }, 0)
}, true)
mount.addEventListener('beforeinput', event => {
  if (!editor?.isEditable) event.preventDefault()
}, true)
mount.addEventListener('dragover', event => {
  if (editor?.isEditable && event.dataTransfer?.types.includes('Files')) event.preventDefault()
})
mount.addEventListener('drop', event => {
  const files = Array.from(event.dataTransfer?.files ?? []).filter(file => file.type.startsWith('image/'))
  if (!files.length) return
  event.preventDefault()
  event.stopPropagation()
  if (!editor?.isEditable) return
  const position = editor.view.posAtCoords({ left: event.clientX, top: event.clientY })
  if (position) editor.commands.setTextSelection(normalizeContextMenuCaretPosition(editor, position.pos))
  void importImageFiles(files)
}, true)
mount.addEventListener('copy', event => {
  if (!editor || !(event.target instanceof Element) || event.target.closest('input, textarea, .markleaf-expanded-source') || editor.state.selection.empty || !event.clipboardData) return
  const selection = exportEditorSelection(editor)
  event.clipboardData.setData('text/plain', selection.text)
  event.clipboardData.setData('text/html', selection.html)
  event.preventDefault()
}, true)
let zoomTimer: ReturnType<typeof setTimeout> | undefined
let wheelZoom: number | undefined
mount.addEventListener('wheel', event => {
  if (!event.ctrlKey || !settings.ctrlWheelZoom) return
  event.preventDefault()
  wheelZoom = Math.max(50, Math.min(200, (wheelZoom ?? settings.zoom) + (event.deltaY < 0 ? 10 : -10)))
  clearTimeout(zoomTimer)
  zoomTimer = setTimeout(() => { post({ type: 'updateSetting', key: 'zoom', value: wheelZoom! }); wheelZoom = undefined }, 120)
}, { passive: false })
mount.addEventListener('contextmenu', event => {
  if (!editor || !(event.target instanceof Element)
    || event.target.closest('textarea, input, .markleaf-expanded-source')) return
  selectEditorContextAt(editor, { left: event.clientX, top: event.clientY })
})
let scrollFrame = 0
window.addEventListener('scroll', () => {
  if (scrollFrame) return
  scrollFrame = requestAnimationFrame(() => {
    scrollFrame = 0
    vscode.setState({ mode, scrollTop: window.scrollY })
  })
}, { passive: true })
let appliedTheme: string | undefined
function updateTheme(): void {
  const dark = settings.colorTheme === 'vscode' ? document.body.classList.contains('vscode-dark') || document.body.classList.contains('vscode-high-contrast')
    : ['apple-dark', 'dark', 'deep-sea', 'espresso', 'high-contrast-dark', 'morandi-dark', 'pure-black'].includes(settings.colorTheme)
  document.body.classList.toggle('markleaf-theme-dark', dark)
  const highContrast = settings.colorTheme === 'vscode'
    ? document.body.classList.contains('vscode-high-contrast') || document.body.classList.contains('vscode-high-contrast-light')
    : settings.colorTheme.startsWith('high-contrast-')
  document.body.toggleAttribute('data-markleaf-soft-dark', dark && !highContrast)
  const theme = JSON.stringify([settings.colorTheme, document.body.dataset.vscodeThemeId, dark, highContrast])
  const changed = appliedTheme !== undefined && appliedTheme !== theme
  appliedTheme = theme
  // Scrollbar and motion preferences also change body.class. Only actual
  // theme changes invalidate diagrams, including light-to-light themes.
  if (changed) rerenderMermaidElements(mount)
}
const themeObserver = new MutationObserver(updateTheme)
themeObserver.observe(document.body, { attributes: true, attributeFilter: ['class', 'data-vscode-theme-id'] })

let activeExport: { id: number; controller: AbortController } | undefined
let loading: ExtensionMessage[] | undefined
window.addEventListener('message', (event: MessageEvent<ExtensionMessage>) => {
  const message = event.data
  if (loading) {
    const last = loading.at(-1)
    const merged = last?.type === 'document' && (message?.type === 'document' || message?.type === 'documentChanges')
      ? initialSnapshot(last, message) : undefined
    if (merged) loading[loading.length - 1] = merged
    else loading.push(message)
    return
  }
  if (!editor && message?.type === 'document' && largeDocument(message.markdown)) {
    loading = [message]
    rendering.loading(message.markdown)
    // Give the webview a paint before the synchronous Markdown parser starts.
    setTimeout(() => {
      const queued = loading!
      loading = undefined
      if (!disposed) { rendering.parsing(); queued.forEach(receive) }
    }, 40)
  } else receive(message)
})
function receive(message: ExtensionMessage) {
  if (!message || typeof message.type !== 'string') return
  try {
    switch (message.type) {
      case 'exportOptions': {
        closeToolbarMenus()
        void import('@markleaf/editor-core/export').then(({ automaticExportTitle }) => {
          exportDialog.open(message.options, language, automaticExportTitle(editor?.getHTML() ?? '', message.filename ?? ''))
          updateFocus()
        })
        break
      }
      case 'exportFinished': exportDialog.finished(message.message, message.error); break
      case 'stopExport':
        if (activeExport?.id === message.requestId) activeExport.controller.abort()
        break
      case 'renderExport': {
        activeExport?.controller.abort()
        const controller = new AbortController()
        activeExport = { id: message.requestId, controller }
        const { requestId, markdown, title, options, settings, language } = message
        void import('./vscode-export').then(module => module.renderExportSnapshot(markdown, title, options, settings, language, controller.signal))
          .then(result => { if (!controller.signal.aborted) post({ type: 'exportRendered', requestId, result }) },
            error => { if (!controller.signal.aborted) post({ type: 'exportRendered', requestId, error: error instanceof Error ? error.message : String(error) }) })
          .finally(() => { if (activeExport?.controller === controller) activeExport = undefined })
        break
      }
      case 'documentChanges': sync.receiveChanges(message); break
      case 'document': sync.receiveDocument(message); break
      case 'permission': writable = message.writable; sync.permissionChanged(writable); updateStatus(); break
      case 'draftOpened': draftOpened = true; updateStatus(); break
      case 'recovered': recover.disabled = false; pendingActions.length = 0; sync.reset(message.document); break
      case 'requestAction': action(message.action); break
      case 'requestFormatCommand': runFormatCommand(message.command); break
      case 'shortcutSaved':
        updateShortcuts(message.shortcuts)
        shortcutDialog.saved(message.requestId, message.shortcuts, message.error)
        break
      case 'actionFinished': actionInFlight = false; actionState = undefined; interactions?.clearHighlight(); runNextAction(); break
      case 'accepted': sync.accept(message.sequence, message.version); break
      case 'rejected': sync.reject(message.sequence, message.error); break
      case 'flush':
        if (message.navigation) navigationRequests.add(message.requestId)
        flushWhenSettled(message.requestId)
        break
      case 'revealHeading': {
        const heading = editor && headingLines(editor, renderSource).find(h => h.line === message.line)
        const doc = editor?.state.doc
        if (heading) requestAnimationFrame(() => {
          if (editor?.state.doc === doc) reading?.revealHeading(heading.position)
        })
        break
      }
      case 'command': command(message.command, message.text, true); break
      case 'images':
        for (const [path, url] of Object.entries(message.urls)) {
          const refresh = imageUrls.has(path)
          imageUrls.set(path, url)
          if (refresh && url) {
            for (const image of mount.querySelectorAll<HTMLImageElement>('img[data-markleaf-path]')) {
              if (image.dataset.markleafPath === path) image.src = url
            }
          }
          requestedImages.delete(path)
          for (const image of waitingImages.get(path) ?? []) {
            if (image.dataset.markleafPath === path && url) image.src = url
          }
          waitingImages.delete(path)
        }
        break
      case 'settings':
        updateShortcuts(message.shortcuts ?? { overrides: {}, scope: 'user' })
        settings = message.settings
        customCss = message.customCss ?? ''
        language = message.language ?? 'zh-Hans'
        localizeChrome(language)
        updateEncodingLabel()
        const zoom = document.querySelector<HTMLButtonElement>('footer [data-action="zoomReset"]')
        if (zoom) { zoom.textContent = settings.zoom + '%'; zoom.title = chromeLabel('zoomReset', language) }
        const exportLabels = exportStrings(language)
        for (const label of document.querySelectorAll<HTMLElement>('[data-export-label]')) label.textContent = exportLabels[label.dataset.exportLabel as keyof typeof exportLabels]
        if (!editor && !initialState?.mode) mode = settings.defaultMode
        reading?.apply(settings, customCss, language)
        updateTheme()
        updateStatus()
        break
      case 'error':
        recover.disabled = false
        noticeError = message.message
        noticeText.textContent = message.message
        notice.hidden = false
        break
    }
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    rendering.failed(!sync.pending && !sync.conflict)
    renderingFailed = true
    editor?.setEditable(false, false)
    mount.dataset.readOnly = 'true'
    modeButton.disabled = true
    noticeError = chromeLabel('failed', language) + ' · ' + message
    noticeText.textContent = noticeError
    status.textContent = chromeLabel('failed', language)
    notice.hidden = false
    post({ type: 'error', message })
  }
}
window.addEventListener('pagehide', () => {
  activeExport?.controller.abort()
  rendering.dispose()
  reportFocus(null)
  disposed = true
  for (const reader of fileReaders) reader.abort()
  fileReaders.clear()
  waitingImages.clear()
  themeObserver.disconnect()
  chromeResize.disconnect()
  window.removeEventListener('resize', positionToolbarMenus)
  interactions?.dispose()
  findBar?.dispose()
  reading?.dispose()
  unbindShortcuts?.()
  shortcutDialog.dispose()
  exportDialog.dispose()
  cancelAnimationFrame(scrollFrame)
  clearTimeout(zoomTimer)
  clearTimeout(pruneTimer)
  editor?.destroy()
})
updateShortcuts({ overrides: {}, scope: 'user' })
post({ type: 'ready', mac })
updateFocus()
