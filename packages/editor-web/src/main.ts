import '@markleaf/editor-core/styles.css'
import { resolveNativeCapabilities, nativeImageResources } from './native-capabilities'
import { setTableLayoutEnabled, clearAllTableLayouts } from '@markleaf/editor-core'
import { handleMermaidImageExport } from './media-export-host'
import { createTypographyCoordinator, type TypographyCoordinator } from '@markleaf/editor-core'
import {
  Selection,
  createEditorInteractions,
  createReadingBehavior,
  getDocumentOutline,
  getActiveOutlinePosition,
  scrollToHeadingAnchor,
  resolveTypographyStyle,
  resolveMermaidTheme,
  createEditor,
  resetInlineInput,
  clearFindHighlights,
  executeEditorCommand,
  setEditorFormatPreview,
  exportEditorSelection,
  exportSelectedMermaidImage,
  findInEditor,
  findFootnoteDefinitionBody,
  getEditorCommandPresentation,
  getEditorStatus,
  createTypographyMeasurementService,
  parseTypographyProjectionCommand,
  selectEditorContextAt,
  setEditorFocusMode,
  getMarkdown,
  setAutoConvertUnsafeEmphasis,
  setMarkdownEditingSettings,
  captureVisualSelection,
  collapseVisualSelection,
  getSourceModeJumpTarget,
  isLocalFileLink,
  replaceAllInEditor,
  replaceCurrentInEditor,
  replaceEditorDocument,
  pasteMarkdownText,
  pasteMarkdownTextWithResult,
  pasteMarkdownAsPlainText,
  pasteClipboardContentWithResult,
  shouldParsePastedTextAsMarkdown,
  resetEditorViewport,
  setBlockHandleVisible,
  setBlockTypeLabels,
  setCodeBlockControlHandlers,
  setCodeHighlightVisible,
  setExternalCodeFormatter,
  setEditorSharedStrings,
  restoreVisualSelection,
  type VisualSelectionSnapshot,
  type CodeFormatResult,
  collectTopLevelReadingBlocks,
  isReadingAnchorInput,
  normalizeReadingAnchor,
  resolveReadingAnchorOrdinal,
  type ReadingAnchor,
} from '@markleaf/editor-core'
import {
  rerenderMermaidElements,
  setMermaidStrings,
  SourceEditor,
  type UnsafeEmphasisRequest,
  isPlainTextDocumentType,
  type DocumentType,
  preserveViewportDuringLayoutChange,
  type ViewportAnchorReader,
  setImageResourceResolver,
  normalizeSharedEditorLanguage,
  sharedEditorStrings,
  isHostCommandAllowed,
} from '@markleaf/editor-core'
import { SourceScrollbarOverlay } from './source-scrollbar'
// 原生宿主消息协议不属于内核，由 macOS / Windows 适配层持有。
import {
  isHostMessage,
  isRestoreViewportPayload,
  postToHost,
  postToHostWithAdditionalObjects,
  protocolVersion,
  type HostMessage,
} from './protocol'


const editorElement = document.querySelector<HTMLElement>('#editor')

if (!editorElement) {
  throw new Error('Editor mount element was not found.')
}
const editorMount = editorElement
const sourceMount = document.querySelector<HTMLElement>('#source-editor')!
const sourceToggle = document.querySelector<HTMLButtonElement>('#source-toggle')!

const hostCapabilities = resolveNativeCapabilities(window.chrome?.webview?.hostPlatform)
const isMacHost = window.chrome?.webview?.hostPlatform === 'macOS'
const isAndroidHost = window.chrome?.webview?.hostPlatform === 'Android'
const usesNativeFormatMenu = ['macOS', 'Windows'].includes(window.chrome?.webview?.hostPlatform ?? '')
document.documentElement.classList.toggle('markleaf-host-macos', isMacHost)
document.documentElement.classList.toggle('markleaf-host-linux', window.chrome?.webview?.hostPlatform === 'Linux')
document.documentElement.classList.toggle('markleaf-host-android', window.chrome?.webview?.hostPlatform === 'Android')
// 部分 Android Chromium WebView 的 vh 视口单位解析为 0（innerHeight 正常），
// 导致 100vh 布局与浮层 max-height 全部塌陷。用真实像素覆盖 --ml-vh
// （styles.css 所有视口单位用量均经该变量换算），随窗口尺寸变化维护。
if (isAndroidHost) {
  const applyViewportUnitShim = () => {
    const viewportHeight = window.innerHeight
    if (viewportHeight > 0) {
      document.documentElement.style.setProperty('--ml-vh', `${viewportHeight / 100}px`)
    }
  }
  applyViewportUnitShim()
  window.addEventListener('resize', applyViewportUnitShim)
}
// dev 分层隔离实验（?fakehost&nothemed）可关闭主题化托管选区；生产环境
// __markleafTestFlags 未定义 → 维持 hostCapabilities 判定。
const themedVisualSelectionEnabled = (() => {
  const flags = (window as { __markleafTestFlags?: { themedSelection?: boolean } }).__markleafTestFlags
  return flags?.themedSelection === false ? false : hostCapabilities.usesThemedVisualSelection
})()
document.documentElement.classList.toggle(
  'markleaf-themed-visual-selection',
  themedVisualSelectionEnabled,
)

let documentId: string = crypto.randomUUID()
let documentLoaded = false
let scrollRestoreGeneration = 0
let revision = 0
let savedMarkdown: string | null = ''
let reportedContentDirty = false
let compositionActive = false
let compositionChanged = false
let suppressUpdate = false
let lastOutlinePosition: number | null | undefined
let outlineTimer = 0
const pendingExternalCodeFormats = new Map<string, (result: CodeFormatResult) => void>()
let externalFormatterLanguages: string[] = []
let sourceEditor: SourceEditor | null = null
let sourceMode = false
let sourceScrollbarOverlay: SourceScrollbarOverlay | null = null
let sourceEditorStateFrame = 0
let sourceIndentWidth = 2
let visualSelectionBeforeSourceMode: VisualSelectionSnapshot | null = null
// 混合前端右键菜单（粗体/斜体/下划线工具栏）是否启用：由宿主下发，仅 Windows 端为 true。
let frontendFormatMenuEnabled = false
let documentType: DocumentType = 'markdown'
let readOnly = false
let editorFocusMode = false
let editorTypewriterMode = false
let autoConvertUnsafeEmphasis = true
let typographyProjectionPreferred = false

setImageResourceResolver(nativeImageResources)
setExternalCodeFormatter({
  languages: externalFormatterLanguages,
  supportsSelectionLineRanges: true,
  selectionLineRangeLanguages: ['java'],
  format: (code, language, selection) => new Promise((resolve, reject) => {
    const requestId = crypto.randomUUID()
    const timeout = window.setTimeout(() => {
      pendingExternalCodeFormats.delete(requestId)
      reject(new Error('formatter host unavailable'))
    }, 15000)
    pendingExternalCodeFormats.set(requestId, result => {
      window.clearTimeout(timeout)
      resolve(result)
    })
    send('codeFormatRequested', selection ? { code, language, ...selection } : { code, language }, requestId)
  }),
})

let tableColumnResizePreferred = true
const editorCreationOptions = {
  codeHighlightVisible: false,
  allowTableColumnResize: true,
  spellCheck: !isAndroidHost,
  suppressTouchFocus: isAndroidHost,
  themedVisualSelection: themedVisualSelectionEnabled,
  handlePaste: handleVisualEditorPaste,
  sourceContextMenu: ({ clientX, clientY }: { clientX: number; clientY: number }) => {
    // 与正文右键路径一致：原生菜单弹出会夺走 WebView 焦点触发 blur；
    // 不打 preserve 标志时 blur 处理器会把公式 NodeSelection 塌缩成
    // TextSelection——KaTeX NodeView 在 NSMenu 同步跟踪期间被重建，
    // 渲染停留中间态，表现为公式变空白蓝框。菜单关闭由 endContextMenu
    // → endContextMenuSession 清除该标志。
    editor.view.dom.dataset.markleafPreserveSelection = '1'
    sendEditorState()
    send('contextMenuRequested', { clientX, clientY, menuHeight: 0, readOnly, sourceMode: false, expandedSource: true,
      menuSessionId: beginContextMenuSession(),
      canStartFormatPainter: false, formatPainterArmed: false })
  },
  sourceSelectionChange: ({ rect, hasSelection }: { rect: { x: number; y: number; w: number; h: number } | null; hasSelection: boolean }) => {
    // Android 宿主的自绘选择工具条读 editorStatusChanged 的 selectionRect;
    // 源码区选区不经过 ProseMirror,这里直接把 DOM 矩形报上去。
    // sourceSelection 让工具条只显示剪切/拷贝/粘贴/全选:源码区是纯文本编辑,
    // 公式/表格等结构化命令不适用。
    if (!isAndroidHost) return
    send('editorStatusChanged', {
      ...getEditorStatus(editor),
      selectionRect: hasSelection ? rect : null,
      selectionFromGesture: hasSelection,
      sourceSelection: hasSelection,
    })
  },
}
let editor = createEditor(editorMount, '', false, editorCreationOptions)
// dev fakehost 页面暴露编辑器实例，供隔离实验检查文档与选区状态。
if ((window as { __markleafTestFlags?: unknown }).__markleafTestFlags) {
  ;(window as { view?: unknown }).view = editor.view
  ;(window as { editor?: unknown }).editor = editor
}
setCodeBlockControlHandlers({
  editLanguage: (position, language) => send('codeBlockLanguageRequested', { position, language }),
  copyCode: text => send('copyCodeBlockRequested', { text }),
})
type SerializedSelection = Parameters<typeof Selection.fromJSON>[1]
let contextMenuSelection: SerializedSelection | null = null
let selectionBeforeContextMenu: SerializedSelection | null = null
let contextMenuCommandCommitted = false
let menuSessionSequence = 0
let activeMenuSessionId: number | null = null

function beginContextMenuSession(): number {
  setEditorFormatPreview(editor, null)
  activeMenuSessionId = ++menuSessionSequence
  return activeMenuSessionId
}

function restoreContextSelection(selection: SerializedSelection): void {
  editor.view.dispatch(editor.state.tr.setSelection(Selection.fromJSON(editor.state.doc, selection)))
}

// WebKit collapses an existing selection to the clicked word during a
// right-button mousedown. Capture the selection before that default action so
// a right click inside the selection can still operate on the whole range.
document.addEventListener('mousedown', (event) => {
  if (!editorMount.contains(event.target as Node)) return
  // A left click starts a new selection context. Keep the last non-empty
  // selection only for right-click preservation.
  if (event.button === 0) {
    selectionBeforeContextMenu = null
    // A new editor gesture owns the selection now. Native menu dismissal may
    // arrive after its fade-out; it must not restore the range saved before
    // this click or deliver another hover preview over the new caret.
    if (activeMenuSessionId !== null) endContextMenuSession(false)
    return
  }
  if (event.button === 2) {
    const selection = editor.state.selection
    if (!selection.empty) {
      selectionBeforeContextMenu = selection.toJSON()
      // WebKit uses mousedown to shrink a selection to the clicked word. Let
      // contextmenu still fire, but keep ProseMirror from seeing the press so
      // the selected range stays at its source.
      event.preventDefault()
      event.stopPropagation()
    }
  }
}, { capture: true })
let lastVisualSelection = captureVisualSelection(editor)
const readingBehavior = createReadingBehavior(() => editor)
const scrollEditorCursorToCenter = readingBehavior.cursorMoved
let typographyController: TypographyCoordinator | null = null
let typographyControllerEditor: typeof editor | null = null

function typographyProjectionAllowed(): boolean {
  return !sourceMode && documentType === 'markdown'
}

function updateTypographyProjection(): void {
  if (!typographyController || typographyControllerEditor !== editor) {
    typographyController?.dispose()
    typographyControllerEditor = editor
    typographyController = createTypographyCoordinator({
      editor,
      measurement: createTypographyMeasurementService(document),
      clock: () => performance.now(),
      requestFrame: callback => window.requestAnimationFrame(callback),
      cancelFrame: id => window.cancelAnimationFrame(id),
      onDiagnostics: diagnostics => send('typographyProjectionChanged', diagnostics),
      onTrace: window.__markleafTypographyTrace === true ? trace => send('typographyTrace', trace) : undefined,
    })
  }
  typographyController.setEnabled(typographyProjectionPreferred && typographyProjectionAllowed())
  typographyController.invalidate('mode')
}

function scheduleTypographyProjectionUpdate(): void {
  typographyController?.invalidate('style')
}
window.addEventListener('beforeunload', () => typographyController?.dispose())
function updateEditorTypewriterMode(scrollToCursor = true): void {
  readingBehavior.setTypewriter(editorTypewriterMode && !sourceMode, scrollToCursor)
}

function updateEditorFocusLine(): void {
  sourceMount.querySelectorAll<HTMLElement>('.markleaf-focus-dim, .markleaf-focus-line').forEach(element => {
    element.classList.remove('markleaf-focus-dim', 'markleaf-focus-line')
  })
  editorMount.classList.remove('markleaf-editor-focus-mode')
  sourceMount.classList.remove('markleaf-editor-focus-mode')
  if (!editorFocusMode || sourceMode) return
  editorMount.classList.add('markleaf-editor-focus-mode')
}

// Native window activation and editor focus are separate states. Re-activating
// the window must not resurrect a caret until the editor itself is focused.
let nativeWindowActive = true
const updateCaretVisibility = (): void => {
  const windowActive = nativeWindowActive
    && document.hasFocus()
    && document.visibilityState !== 'hidden'
  const activeElement = document.activeElement
  const visualHasFocus = activeElement !== null && editor.view.dom.contains(activeElement)
  const sourceHasFocus = sourceEditor !== null
    && activeElement !== null
    && sourceEditor.view.dom.contains(activeElement)
  const visualFocused = !readOnly && !editorMount.hidden && visualHasFocus
  const sourceFocused = !readOnly && !sourceMount.hidden && sourceHasFocus
  document.documentElement.classList.toggle('markleaf-window-inactive', !windowActive)
  document.documentElement.classList.toggle(
    'markleaf-editor-caret-visible',
    windowActive && (visualFocused || sourceFocused),
  )
}

const setNativeWindowActive = (active: boolean): void => {
  nativeWindowActive = active
  if (!active) {
    const activeElement = document.activeElement
    if (activeElement && (editorMount.contains(activeElement) || sourceMount.contains(activeElement))) {
      ;(activeElement as HTMLElement).blur()
    }
  }
  updateCaretVisibility()
}

declare global {
  interface Window {
    __markleafSetWindowActive?: (active: boolean) => void
  }
}



window.__markleafSetWindowActive = setNativeWindowActive
window.addEventListener('blur', () => setNativeWindowActive(false))
window.addEventListener('focus', () => setNativeWindowActive(true))
document.addEventListener('visibilitychange', updateCaretVisibility)
document.addEventListener('focusin', updateCaretVisibility)
document.addEventListener('focusout', () => window.setTimeout(updateCaretVisibility, 0))
updateCaretVisibility()

const interactions = createEditorInteractions({
  singleTapToEditAtoms: isAndroidHost,
  mount: editorMount, getEditor: () => editor, enabled: () => !sourceMode && !readOnly,
  onMenu: (position, rect) => send('blockMenuRequested', { clientX: rect.left, clientY: rect.bottom + 10, position }),
  label: sharedEditorStrings('zh-Hans', hostCapabilities.primaryActivationModifier).blockHandleAria,
  onStateChanged: () => sendEditorState(),
  links: {
    primaryModifier: hostCapabilities.primaryActivationModifier,
    openLink: url => send('openLink', { url }),
    missingFootnote: (kind, label) => send(kind === 'definition' ? 'footnoteDefinitionMissing' : 'footnoteReferenceMissing', { label }),
  },
})
const blockHandleButton = interactions.button
const ensureBlockHandleOverlay = interactions.ensure
const updateBlockHandleOverlay = interactions.update
window.addEventListener('unload', () => {
  if (sourceEditorStateFrame) window.cancelAnimationFrame(sourceEditorStateFrame)
  interactions.dispose()
  readingBehavior.dispose()
})

let baseCss = ''
let styleCatalog: { id: string; css: string; dependsOn?: string }[] = []

type VisualVariablePayload = {
  lineHeight: string
  fontSize: string
  maxWidth: string
  sourceFontSize: string
  sourceFontFamily: string
  cjkLanguage: string
  visualCjkAutoSpacing: boolean
  allowTableColumnResize?: boolean
  visualAdaptiveJustification?: boolean
  visualScale?: number
  ignoreMaxWidth: boolean
  usePointerAnchor?: boolean
  anchorX?: number | null
  anchorY?: number | null
}

declare global {
  interface Window {
    __markleafApplyVisualVariables?: (payload: VisualVariablePayload) => void
    __markleafClearStartupBackground?: () => void
  }
}

const currentCaretViewportAnchor: ViewportAnchorReader = () => {
  try {
    if (sourceMode && sourceEditor) {
      const head = sourceEditor.view.state.selection.main.head
      const coords = sourceEditor.view.coordsAtPos(head)
      if (coords && coords.bottom >= 0 && coords.top <= window.innerHeight) {
        return {
          top: (coords.top + coords.bottom) / 2,
          container: sourceEditor.view.scrollDOM,
        }
      }
    }

    const coords = editor.view.coordsAtPos(editor.state.selection.head)
    if (coords.bottom < 0 || coords.top > window.innerHeight) {
      return null
    }
    return { top: (coords.top + coords.bottom) / 2 }
  } catch {
    // The editor can be between document replacement and its first layout pass.
    // preserveViewportDuringLayoutChange will fall back to a visible block anchor.
    return null
  }
}

type PointerPoint = { x: number; y: number }

// Keep the actual mouse/pointer location independent from the text selection. Menu and
// keyboard zoom commands do not carry an event coordinate, so they use the latest point seen
// by the editor. Wheel/pinch events may provide an explicit point from the native shim.
let lastPointerPoint: PointerPoint | null = null
const rememberPointerPoint = (event: MouseEvent | PointerEvent) => {
  if (Number.isFinite(event.clientX) && Number.isFinite(event.clientY)) {
    lastPointerPoint = { x: event.clientX, y: event.clientY }
  }
}
window.addEventListener('mousemove', rememberPointerPoint, { passive: true })
window.addEventListener('pointermove', rememberPointerPoint, { passive: true })

function pointerViewportAnchor(explicitPoint?: PointerPoint): ViewportAnchorReader {
  const point = explicitPoint ?? lastPointerPoint
  if (!point) {
    return () => null
  }

  try {
    if (sourceMode && sourceEditor) {
      const position = sourceEditor.view.posAtCoords({ x: point.x, y: point.y })
      if (position === null) {
        return () => null
      }
      const readTop = () => {
        try {
          const coords = sourceEditor?.view.coordsAtPos(position)
          return coords ? (coords.top + coords.bottom) / 2 : Number.NaN
        } catch {
          return Number.NaN
        }
      }
      const top = readTop()
      if (!Number.isFinite(top)) {
        return () => null
      }
      return () => ({ top, container: sourceEditor?.view.scrollDOM, readTop })
    }

    const resolved = editor.view.posAtCoords({ left: point.x, top: point.y })
    if (!resolved) {
      return () => null
    }
    const position = resolved.pos
    const readTop = () => {
      try {
        const coords = editor.view.coordsAtPos(position)
        return (coords.top + coords.bottom) / 2
      } catch {
        return Number.NaN
      }
    }
    const top = readTop()
    if (!Number.isFinite(top)) {
      return () => null
    }
    return () => ({ top, readTop })
  } catch {
    // The editor can be between document replacement and its first layout pass.
    return () => null
  }
}

// The native host changes these variables for zoom and typography settings. Zoom uses the
// actual mouse pointer as its anchor; other visual changes retain the active caret position.
window.__markleafApplyVisualVariables = (payload) => {
  const explicitPoint = Number.isFinite(payload.anchorX) && Number.isFinite(payload.anchorY)
    ? { x: payload.anchorX as number, y: payload.anchorY as number }
    : undefined
  const anchorReader = payload.usePointerAnchor === true
    ? pointerViewportAnchor(explicitPoint)
    : currentCaretViewportAnchor
  preserveViewportDuringLayoutChange(() => {
    const tableScale = typeof payload.visualScale === 'number' && Number.isFinite(payload.visualScale) && payload.visualScale > 0 ? payload.visualScale : 1
    document.documentElement.style.setProperty('--ml-table-scale', String(tableScale))
    document.documentElement.style.setProperty('--ml-line-height', payload.lineHeight)
    document.documentElement.style.setProperty('--ml-font-size', payload.fontSize)
    document.documentElement.style.setProperty('--ml-max-width', payload.maxWidth)
    document.documentElement.style.setProperty('--ml-source-font-size', payload.sourceFontSize)
    document.documentElement.style.setProperty('--ml-source-font-family', payload.sourceFontFamily)
    document.documentElement.setAttribute('lang', payload.cjkLanguage)
    document.documentElement.style.setProperty('--ml-cjk-lang', payload.cjkLanguage)
    document.documentElement.classList.toggle('markleaf-cjk-autospace', payload.visualCjkAutoSpacing)
    document.documentElement.classList.toggle('markleaf-ignore-max-width', payload.ignoreMaxWidth === true)
  }, anchorReader)
  if (typeof payload.allowTableColumnResize === 'boolean' && payload.allowTableColumnResize !== tableColumnResizePreferred) {
    tableColumnResizePreferred = payload.allowTableColumnResize
    editorCreationOptions.allowTableColumnResize = tableColumnResizePreferred
    setTableLayoutEnabled(editor, tableColumnResizePreferred)
    sendEditorState()
  }
  // Hosts own the persisted preference. Older payloads retain the current
  // choice, and repeated zoom updates must not reset the coordinator.
  if (typeof payload.visualAdaptiveJustification === 'boolean'
    && payload.visualAdaptiveJustification !== typographyProjectionPreferred) {
    typographyProjectionPreferred = payload.visualAdaptiveJustification
    updateTypographyProjection()
  }
  // Zoom changes glyph metrics without changing the editor mount's box width.
  // Invalidate the projection explicitly so nowrap line decorations are rebuilt
  // against the new font size before they can overflow the viewport.
  scheduleTypographyProjectionUpdate()
}

let editorLoc: Record<string, string> = {}

function applyAlertTitleLocalization(loc: Record<string, string>): void {
  const root = document.documentElement
  root.style.setProperty('--markleaf-alert-note-title', JSON.stringify(loc.alertNote ?? '备注'))
  root.style.setProperty('--markleaf-alert-tip-title', JSON.stringify(loc.alertTip ?? '提示'))
  root.style.setProperty('--markleaf-alert-important-title', JSON.stringify(loc.alertImportant ?? '重要'))
  root.style.setProperty('--markleaf-alert-warning-title', JSON.stringify(loc.alertWarning ?? '警告'))
  root.style.setProperty('--markleaf-alert-caution-title', JSON.stringify(loc.alertCaution ?? '注意'))
}

function applyFindBarLocalization(loc: Record<string, string>): void {
  editorLoc = loc
  applyAlertTitleLocalization(loc)
  promoteHeadingButton.textContent = loc.formatPromoteHeading ?? '标+'
  promoteHeadingButton.ariaLabel = loc.formatPromoteHeading ?? 'Promote heading'
  demoteHeadingButton.textContent = loc.formatDemoteHeading ?? '标-'
  demoteHeadingButton.ariaLabel = loc.formatDemoteHeading ?? 'Demote heading'
}

function send(
  type: Parameters<typeof postToHost>[0]['type'],
  payload?: unknown,
  requestId?: string,
): void {
  postToHost({
    protocolVersion,
    type,
    requestId,
    documentId,
    revision,
    payload,
  })
}

function getEditorScrollTop(): number {
  const value = sourceMode && sourceEditor
    ? sourceEditor.view.scrollDOM.scrollTop
    : Math.max(
      document.scrollingElement?.scrollTop ?? 0,
      document.documentElement.scrollTop ?? 0,
      document.body.scrollTop ?? 0,
      editorMount.scrollTop ?? 0,
    )
  return Number.isFinite(value) && value >= 0 ? value : 0
}

function captureReadingAnchor(): ReadingAnchor | null {
  if (sourceMode && sourceEditor) return sourceEditor.getReadingAnchor()

  const blocks = collectTopLevelReadingBlocks(editor.state.doc)
  const total = blocks.length
  if (total === 0) return null

  const content = document.querySelector<HTMLElement>('.markleaf-document') ?? editorMount
  const contentTop = content.getBoundingClientRect().top
  for (const block of blocks) {
    const dom = editor.view.nodeDOM(block.position)
    if (!(dom instanceof HTMLElement)) continue
    const rect = dom.getBoundingClientRect()
    if (rect.height <= 0 || rect.bottom <= contentTop + 1) continue

    return normalizeReadingAnchor({
      kind: 'visual',
      ordinal: block.ordinal,
      total,
      token: block.text,
      fraction: Math.min(1, Math.max(0, (contentTop - rect.top) / rect.height)),
    })
  }

  return normalizeReadingAnchor({
    kind: 'visual',
    ordinal: blocks.length - 1,
    total,
    token: blocks.at(-1)?.text ?? '',
    fraction: 0,
  })
}

function restoreReadingAnchorAfterLayout(anchor: ReadingAnchor): void {
  if (sourceMode && sourceEditor) {
    sourceEditor.setReadingAnchor(anchor)
    return
  }

  const content = document.querySelector<HTMLElement>('.markleaf-document') ?? editorMount

  const apply = () => {
    // Images, fonts, and editor transactions can replace the rendered block
    // between retries. Resolve the block and DOM node for each attempt instead
    // of retaining a detached node from the first pass.
    const blocks = collectTopLevelReadingBlocks(editor.state.doc)
    if (blocks.length === 0) return
    const ordinal = resolveReadingAnchorOrdinal(anchor, blocks.map(block => block.text))
    const block = blocks[ordinal]
    const dom = block ? editor.view.nodeDOM(block.position) : null
    if (!(dom instanceof HTMLElement)) return
    const rect = dom.getBoundingClientRect()
    if (rect.height <= 0) return
    const contentTop = content.getBoundingClientRect().top
    const scrollTop = getEditorScrollTop()
    const target = scrollTop + rect.top - contentTop + anchor.fraction * rect.height
    window.scrollTo({ top: Math.max(0, target), behavior: 'auto' })
  }

  const generation = ++scrollRestoreGeneration
  const restore = () => {
    if (generation === scrollRestoreGeneration) apply()
  }
  restore()
  window.requestAnimationFrame(restore)
  window.requestAnimationFrame(() => window.requestAnimationFrame(restore))
  window.setTimeout(restore, 50)
  window.setTimeout(restore, 150)
  window.setTimeout(restore, 300)
  if (document.fonts) void document.fonts.ready.then(restore)
  for (const image of Array.from(editorMount.querySelectorAll<HTMLImageElement>('img'))) {
    if (!image.complete) image.addEventListener('load', restore, { once: true })
  }
}

function restoreEditorScrollTop(value: unknown): void {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 0) return
  const top = Math.max(0, value)
  if (sourceMode && sourceEditor) {
    sourceEditor.view.scrollDOM.scrollTop = top
    return
  }
  const scrollingElement = document.scrollingElement ?? document.documentElement
  scrollingElement.scrollTop = top
  document.documentElement.scrollTop = top
  document.body.scrollTop = top
}

function restoreEditorScrollTopAfterLayout(value: unknown, readingAnchor?: ReadingAnchor | null): void {
  const generation = ++scrollRestoreGeneration
  const restore = () => {
    if (generation === scrollRestoreGeneration) restoreEditorScrollTop(value)
  }
  restore()
  window.requestAnimationFrame(() => window.requestAnimationFrame(restore))
  window.setTimeout(restore, 50)
  window.setTimeout(restore, 150)
  window.setTimeout(restore, 300)
  if (document.fonts) void document.fonts.ready.then(restore)
  for (const image of Array.from(editorMount.querySelectorAll<HTMLImageElement>('img'))) {
    if (!image.complete) image.addEventListener('load', restore, { once: true })
  }
  if (readingAnchor) {
    const applyAnchor = () => {
      if (generation === scrollRestoreGeneration) restoreReadingAnchorAfterLayout(readingAnchor)
    }
    window.setTimeout(applyAnchor, 50)
    window.setTimeout(applyAnchor, 150)
    window.setTimeout(applyAnchor, 300)
    if (document.fonts) void document.fonts.ready.then(applyAnchor)
  }
}

function sendWithAdditionalObjects(
  type: Parameters<typeof postToHost>[0]['type'],
  payload: unknown,
  additionalObjects: object[],
): void {
  postToHostWithAdditionalObjects({
    protocolVersion,
    type,
    documentId,
    revision,
    payload,
  }, additionalObjects)
}

function sendOutline(): void {
  const headings = sourceMode
    ? sourceEditor?.getSourceChapters() ?? []
    : getDocumentOutline(editor)
  send('outlineChanged', { headings })
}

function scheduleOutline(): void {
  window.clearTimeout(outlineTimer)
  outlineTimer = window.setTimeout(sendOutline, 250)
}

function sendOutlineSelection(position: number | null): void {
  if (position === lastOutlinePosition) {
    return
  }
  lastOutlinePosition = position
  send('outlineSelectionChanged', { position })
}

function sendOutlineSelectionFromCursor(): void {
  sendOutlineSelection(
    sourceMode
      ? sourceEditor?.getActiveSourceChapterPosition('cursor') ?? null
      : getActiveOutlinePosition(editor, 'cursor'),
  )
}

function sendOutlineSelectionFromScroll(): void {
  // Hiding the visual editor resets the window scroll. CodeMirror owns a
  // separate scroller, so this event cannot identify its visible heading.
  if (!sourceMode) sendOutlineSelection(getActiveOutlinePosition(editor, 'scroll'))
}

function sendCommandState(): void {
  const sourceSelection = sourceEditor?.view.state.selection.main
  const state = getEditorCommandPresentation(editor, {
    readOnly, sourceMode, documentType, focusMode: editorFocusMode, typewriterMode: editorTypewriterMode,
  }, {
    ...(sourceEditor && sourceSelection ? {
      canUndo: sourceEditor.canUndo(), canRedo: sourceEditor.canRedo(), hasSelection: !sourceSelection.empty,
    } : {}),
    ...interactions.state(),
  })
  send('commandStateChanged', { ...state, sourceMode, readOnly })
}

function selectionRectForToolbar(
  ed: { state: { selection: { empty: boolean; from: number; to: number; head: number } }; view: { coordsAtPos(pos: number): { left: number; right: number; top: number; bottom: number } } },
): { x: number; y: number; w: number; h: number } | null {
  // 可视化模式的选区矩形（WebView 视口 CSS 坐标）：Android 宿主用它定位自绘
  // 选择工具条，随拖动手柄实时跟随。空选区返回 null（工具条隐藏）。
  if (sourceMode) return null
  const selection = ed.state.selection
  try {
    if (selection.empty) {
      // 空选区（caret）：双击菜单需要光标位置兜底（iOS caret 菜单对等）
      const caret = ed.view.coordsAtPos(selection.head)
      return { x: caret.left, y: caret.top, w: 0, h: caret.bottom - caret.top }
    }
    const start = ed.view.coordsAtPos(selection.from)
    const end = ed.view.coordsAtPos(selection.to)
    const x = Math.min(start.left, end.left)
    const y = Math.min(start.top, end.top)
    const right = Math.max(start.right, end.right)
    const bottom = Math.max(start.bottom, end.bottom)
    return { x, y, w: Math.max(4, right - x), h: Math.max(8, bottom - y) }
  } catch {
    return null
  }
}

function sendEditorStatus(): void {
  if (sourceEditor) {
    send('editorStatusChanged', sourceEditor.getStatus())
    return
  }
  send('editorStatusChanged', {
    ...getEditorStatus(editor),
    selectionRect: selectionRectForToolbar(editor),
    selectionFromGesture: lastSelectionGesture === 'longpress' || lastSelectionGesture === 'doubletap',
  })
}

function sendEditorState(): void {
  sendCommandState()
  sendEditorStatus()
}

function sendDirtyState(force = false): void {
  if (!documentLoaded) return
  const dirty = savedMarkdown === null || getActiveMarkdown() !== savedMarkdown
  if (!force && dirty === reportedContentDirty) return
  reportedContentDirty = dirty
  send('dirtyChanged', { dirty })
}

const updateFormatPainterCursor = () => interactions.update()

function bindEditorEvents(targetEditor: typeof editor): void {
  // dev fakehost 页面暴露编辑器实例，供隔离实验检查文档与选区状态。
  if ((window as { __markleafTestFlags?: unknown }).__markleafTestFlags) {
    ;(window as { view?: unknown }).view = targetEditor.view
    ;(window as { editor?: unknown }).editor = targetEditor
  }
  targetEditor.on('update', ({ transaction }) => {
    // 仅装饰/元数据事务（如块手柄高亮）不改变文档，跳过脏标记与大纲刷新。
    if (!transaction.docChanged) {
      return
    }
    if (targetEditor === editor && !sourceMode) outlineJump = undefined
    // The projected lines can enter the DOM after the host's document-loaded
    // projection refresh. Re-run the post-layout pass once this view update
    // has actually painted.
    if (typographyProjectionPreferred && typographyProjectionAllowed()) {
      typographyController?.invalidate('document')
    }
    if (suppressUpdate || compositionActive) {
      if (compositionActive) {
        compositionChanged = true
      }
      return
    }

    revision += 1
    sendDirtyState()
    scheduleOutline()
    updateBlockHandleOverlay()
    sendEditorState()
  })

  targetEditor.on('selectionUpdate', () => {
    if (targetEditor === editor && !sourceMode) outlineJump = undefined
    updateEditorFocusLine()
    if (!suppressUpdate && targetEditor === editor) scrollEditorCursorToCenter()
    if (!compositionActive) {
      lastVisualSelection = captureVisualSelection(targetEditor)
      send('selectionChanged', {
        from: targetEditor.state.selection.from,
        to: targetEditor.state.selection.to,
        sourceMode: false,
      })
      updateBlockHandleOverlay()
      sendEditorState()
      sendOutlineSelectionFromCursor()
    }
  })

  targetEditor.view.dom.addEventListener('compositionstart', () => {
    compositionActive = true
    compositionChanged = false
  })

  targetEditor.view.dom.addEventListener('compositionend', () => {
    compositionActive = false
    if (compositionChanged) {
      revision += 1
      sendDirtyState()
      scheduleOutline()
      updateBlockHandleOverlay()
      sendEditorState()
    }
    compositionChanged = false
  })
}

bindEditorEvents(editor)
function markSourceChanged(documentChanged: boolean): void {
  if (documentChanged) {
    outlineJump = undefined
    if (sourceEditorStateFrame) {
      window.cancelAnimationFrame(sourceEditorStateFrame)
      sourceEditorStateFrame = 0
    }
    revision += 1
    sendDirtyState()
    scheduleOutline()
    sendEditorState()
    return
  }
  // SelectionChanged is sent immediately so the host can keep cursor state in
  // sync. The heavier command/status payload is coalesced to one update per
  // frame; this avoids rescanning a large selected range for every mousemove.
  if (sourceEditorStateFrame) return
  sourceEditorStateFrame = window.requestAnimationFrame(() => {
    sourceEditorStateFrame = 0
    sendEditorState()
  })
}

function sendSourceSelection(from: number, to: number): void {
  if (from !== outlineJump || to !== from) outlineJump = undefined
  send('selectionChanged', { from, to, sourceMode: true })
}

function attachSourceScrollbarOverlay(): void {
  detachSourceScrollbarOverlay()
  if (!sourceEditor) return
  sourceScrollbarOverlay = new SourceScrollbarOverlay(sourceMount, sourceEditor.view.scrollDOM)
}

function detachSourceScrollbarOverlay(): void {
  sourceScrollbarOverlay?.destroy()
  sourceScrollbarOverlay = null
}

function requestUnsafeEmphasisResolution(request: UnsafeEmphasisRequest): void {
  send('unsafeEmphasisRequested', request, request.id)
}

function getSelectionExport(): { text: string; markdown: string; html: string } {
  if (sourceEditor) {
    const text = sourceEditor.getSelectedText()
    return { text, markdown: text, html: '' }
  }
  return exportEditorSelection(editor)
}

function getActiveMarkdown(): string {
  return sourceEditor?.getText() ?? getMarkdown(editor)
}

// ProseMirror positions and Markdown offsets are not interchangeable. Preserve
// explicit outline navigation independently of the selection used for editing.
type Heading = { level: number; text: string; position: number }
let outlineJump: number | undefined

function correspondingHeading(from: Heading[], to: Heading[], position: number | undefined): Heading | undefined {
  if (position === undefined) return
  const index = from.findIndex(h => h.position === position)
  const heading = from[index]
  if (!heading) return
  const plain = (text: string) => text.replace(/[`*_~]+/g, '').replace(/\s+/g, ' ').trim()
  const title = plain(heading.text)
  const matches = (h: Heading) => h.level === heading.level && plain(h.text) === title
  const occurrence = from.slice(0, index).filter(matches).length
  return to.filter(matches)[occurrence]
}

function setSourceMode(enabled: boolean): void {
  if (documentType === 'plainText') return
  if (enabled === sourceMode) return
  resetInlineInput(editor)
  interactions.cancel()
  updateFormatPainterCursor()
  if (enabled) {
    visualSelectionBeforeSourceMode = captureVisualSelection(editor)
    const jumpTarget = getSourceModeJumpTarget(editor)
    sourceEditor = new SourceEditor(sourceMount, getMarkdown(editor), markSourceChanged, sourceIndentWidth, readOnly, requestUnsafeEmphasisResolution, documentType === 'markdown', sendSourceSelection, isAndroidHost)
    attachSourceScrollbarOverlay()
    editorMount.hidden = true
    sourceMount.hidden = false
    sourceMode = true
    updateEditorTypewriterMode()
    updateEditorFocusLine()
    const chapter = outlineJump === undefined ? undefined
      : correspondingHeading(getDocumentOutline(editor), sourceEditor.getSourceChapters(), outlineJump)
    outlineJump = undefined
    if (chapter) {
      sourceEditor.focus()
      sourceEditor.gotoSourcePosition(chapter.position)
      outlineJump = chapter.position
    } else if (jumpTarget.type === 'tableEnd') {
      sourceEditor.setSelectionToTableEnd(jumpTarget.tableIndex, true)
    } else if (jumpTarget.type === 'afterTable') {
      sourceEditor.setSelectionAfterTableRenderedLines(jumpTarget.tableIndex, jumpTarget.lineOffset, true)
    } else {
      sourceEditor.setSelectionToRenderedLineEnd(jumpTarget.line, true)
    }
  } else {
    const markdown = sourceEditor?.getText() ?? getMarkdown(editor)
    const sourceJump = outlineJump
    const chapters = sourceJump === undefined ? [] : sourceEditor?.getSourceChapters() ?? []
    const visualSelection = visualSelectionBeforeSourceMode
    detachSourceScrollbarOverlay()
    sourceEditor?.destroy()
    sourceEditor = null
    visualSelectionBeforeSourceMode = null
    suppressUpdate = true
    editor = replaceEditorDocument(editor, editorMount, markdown, readOnly, editorCreationOptions)
    bindEditorEvents(editor)
    ensureBlockHandleOverlay()
    suppressUpdate = false
    sourceMount.hidden = true
    editorMount.hidden = false
    sourceMode = false
    updateEditorTypewriterMode()
    if (editorFocusMode) setEditorFocusMode(editor, true)
    updateEditorFocusLine()
    const heading = sourceJump === undefined ? undefined
      : correspondingHeading(chapters, getDocumentOutline(editor), sourceJump)
    outlineJump = undefined
    if (heading) {
      editor.commands.setTextSelection(heading.position + 1)
      editor.view.focus()
      executeEditorCommand(editor, 'scrollToPosition', String(heading.position))
      outlineJump = heading.position
    } else {
      restoreVisualSelection(editor, visualSelection, true)
    }
    lastVisualSelection = captureVisualSelection(editor)
  }
  sendOutline()
  lastOutlinePosition = undefined
  if (outlineJump !== undefined) sendOutlineSelection(outlineJump)
  else sendOutlineSelectionFromCursor()
  updateCaretVisibility()
  updateBlockHandleOverlay()
  updateTypographyProjection()
  sendEditorState()
}

function closeFind(): void {
  if (!sourceMode) clearFindHighlights(editor)
  if (sourceMode) sourceEditor?.focus()
  else editor.commands.focus()
}

function updateFindResult(backwards: boolean): void {
  const result = sourceMode
    ? sourceEditor?.find(findQuery, findCaseSensitive, findWholeWord, backwards) ?? { current: 0, total: 0 }
    : findInEditor(editor, findQuery, findCaseSensitive, findWholeWord, backwards)
  send('findResult', result)
}

function replaceCurrent(): void {
  const result = sourceMode
    ? sourceEditor?.replaceCurrent(findQuery, findReplace, findCaseSensitive, findWholeWord)
      ?? { current: 0, total: 0 }
    : replaceCurrentInEditor(editor, findQuery, findReplace, findCaseSensitive, findWholeWord)
  send('findResult', result)
}

function replaceEveryMatch(): void {
  const count = sourceMode
    ? sourceEditor?.replaceAll(findQuery, findReplace, findCaseSensitive, findWholeWord) ?? 0
    : replaceAllInEditor(editor, findQuery, findReplace, findCaseSensitive, findWholeWord)
  send('findResult', { current: count, total: count, replaced: count })
}

sourceToggle.addEventListener('click', () => setSourceMode(!sourceMode))
window.addEventListener('keydown', event => {
  if (event.defaultPrevented) return
  if (event.key === 'Escape') {
    // Esc 折叠当前选区：视觉/源码编辑器的高亮装饰随选区清空而消失。
    const collapsed = sourceMode
      ? sourceEditor?.collapseSelection() ?? false
      : collapseVisualSelection(editor)
    if (collapsed) {
      event.preventDefault()
      sendEditorState()
    }
  }
})

let scrollFrame = 0
window.addEventListener('scroll', () => {
  if (scrollFrame !== 0) {
    return
  }
  scrollFrame = window.requestAnimationFrame(() => {
    scrollFrame = 0
    sendOutlineSelectionFromScroll()
  })
}, { passive: true })

// ---- 链接 / 注释角标悬停提示（手形光标 + 提示文本） ----
const editorTooltip = document.createElement('div')
editorTooltip.className = 'editor-tooltip'
editorTooltip.hidden = true
document.body.appendChild(editorTooltip)

let tooltipKind: 'link' | 'footnote' | null = null
let tooltipLocalKind: 'file' | 'folder' | null = null
let tooltipDetail: string | null = null
let tooltipHideTimer = 0

function editorTooltipTexts(): { link: string; file: string; folder: string; footnote: string; footnoteNotFound: string } {
  const strings = sharedEditorStrings(
    markleafLanguage,
    hostCapabilities.primaryActivationModifier,
  )
  return {
    link: strings.linkTooltip,
    file: strings.fileLinkTooltip,
    folder: strings.folderLinkTooltip,
    footnote: strings.footnoteTooltip,
    footnoteNotFound: strings.footnoteNotFound,
  }
}

function hideEditorTooltip(delay = 0): void {
  window.clearTimeout(tooltipHideTimer)
  if (delay > 0) {
    tooltipHideTimer = window.setTimeout(() => { editorTooltip.hidden = true }, delay)
  } else {
    editorTooltip.hidden = true
  }
}

function positionEditorTooltip(event: MouseEvent): void {
  window.clearTimeout(tooltipHideTimer)
  editorTooltip.hidden = false
  const rect = editorTooltip.getBoundingClientRect()
  const offset = 14
  let left = event.clientX + offset
  let top = event.clientY + offset
  if (left + rect.width > window.innerWidth - 8) left = Math.max(8, event.clientX - rect.width - offset)
  if (top + rect.height > window.innerHeight - 8) top = Math.max(8, event.clientY - rect.height - offset)
  editorTooltip.style.left = `${left}px`
  editorTooltip.style.top = `${top}px`
}

function buildEditorTooltip(kind: 'link' | 'footnote', detail: string | null, localKind: 'file' | 'folder' | null = null): void {
  const texts = editorTooltipTexts()
  editorTooltip.textContent = ''

  const detailEl = document.createElement('div')
  detailEl.className = 'editor-tooltip-definition'
  if (kind === 'link') {
    detailEl.textContent = detail ?? ''
  } else {
    const body = detail?.trim() ?? ''
    detailEl.textContent = body.length > 0 ? detail! : texts.footnoteNotFound
  }
  editorTooltip.appendChild(detailEl)

  const hint = document.createElement('div')
  hint.className = 'editor-tooltip-hint'
  hint.textContent = kind === 'link'
    ? (localKind === 'folder' ? texts.folder : localKind === 'file' ? texts.file : texts.link)
    : texts.footnote
  editorTooltip.appendChild(hint)
}

function updateEditorTooltip(event: MouseEvent): void {
  const target = event.target
  if (!(target instanceof Element)) {
    tooltipKind = null
    hideEditorTooltip()
    return
  }
  const footnoteEl = target.closest<HTMLElement>('sup[data-footnote-ref]')
  const anchorEl = target.closest<HTMLAnchorElement>('a[href]')
  const kind = footnoteEl ? 'footnote' : anchorEl ? 'link' : null
  if (kind) {
    const localFile = kind === 'link' && isLocalFileLink(anchorEl?.getAttribute('href') ?? '')
    const detail = kind === 'footnote'
      ? findFootnoteDefinitionBody(editor, footnoteEl!.getAttribute('data-footnote-ref') ?? '')
      : (anchorEl?.getAttribute('href') ?? '')
    // A trailing slash explicitly denotes a directory; the host resolves the actual
    // filesystem target when opening, including directories without a trailing slash.
    let path = (detail ?? '').split(/[?#]/, 1)[0] ?? ''
    try { path = decodeURIComponent(path) } catch { /* Keep malformed escapes literal. */ }
    const localKind = localFile ? (/[\\/]$/.test(path) ? 'folder' : 'file') : null
    if (tooltipKind !== kind || tooltipLocalKind !== localKind || tooltipDetail !== detail) {
      tooltipKind = kind
      tooltipLocalKind = localKind
      tooltipDetail = detail
      buildEditorTooltip(kind, detail, localKind)
    }
    positionEditorTooltip(event)
  } else {
    tooltipKind = null
    hideEditorTooltip()
  }
}

editorMount.addEventListener('mousemove', updateEditorTooltip)
editorMount.addEventListener('mouseleave', () => {
  tooltipKind = null
  hideEditorTooltip()
})
editorMount.addEventListener('mousedown', () => {
  tooltipKind = null
  hideEditorTooltip()
})

const formatMenu = document.createElement('div')
formatMenu.id = 'format-menu'
formatMenu.className = 'format-menu'
formatMenu.hidden = true
// 图标不使用 Segoe Fluent Icons 等平台字体（WKWebView 无该字体，会渲染成豆腐块）：
// B/I/U/S 用样式化字母，高亮/格式刷/清除用内联 SVG（currentColor 跟随深浅色）。
const formatButtons: Array<{ command: string; label: string; content: string }> = [
  {
    command: 'toggleBold',
    label: 'Bold',
    content: '<span class="format-menu-glyph format-menu-glyph-bold">B</span>',
  },
  {
    command: 'toggleItalic',
    label: 'Italic',
    content: '<span class="format-menu-glyph format-menu-glyph-italic">I</span>',
  },
  {
    command: 'toggleUnderline',
    label: 'Underline',
    content: '<span class="format-menu-glyph format-menu-glyph-underline">U</span>',
  },
  {
    command: 'toggleStrike',
    label: 'Strikethrough',
    content: '<span class="format-menu-glyph format-menu-glyph-strike">S</span>',
  },
  {
    command: 'toggleHighlight',
    label: 'Text highlight',
    content: '<svg class="format-menu-glyph-svg" viewBox="0 0 16 16" aria-hidden="true"><path d="M8.1 1.8c.2-.45.85-.45 1.05 0l3.1 6.9c.14.32-.02.7-.36.82-.32.12-.68-.04-.82-.36l-.62-1.4H6.8l-.62 1.4c-.14.32-.5.48-.82.36-.34-.12-.5-.5-.36-.82l3.1-6.9ZM7.35 5.9 8.62 3l1.27 2.9H7.35Z"/><rect x="2.2" y="11.2" width="11.6" height="2.6" rx="1.3"/></svg>',
  },
]
const formatButtonElements: HTMLButtonElement[] = []

// 使用 mousedown 让格式命令先于菜单关闭通知提交；同时由当前菜单会话保存的
// 选区在命令执行前恢复，避免不同宿主的菜单跟踪循环改变操作范围。
function attachFormatCommand(button: HTMLButtonElement, command: string): void {
  const previewable = new Set(['toggleBold', 'toggleItalic', 'toggleUnderline', 'toggleStrike', 'toggleHighlight'])
  if (previewable.has(command)) {
    button.addEventListener('mouseenter', () => setEditorFormatPreview(editor, command))
    button.addEventListener('mouseleave', () => setEditorFormatPreview(editor, null))
    button.addEventListener('focus', () => setEditorFormatPreview(editor, command))
    button.addEventListener('blur', () => setEditorFormatPreview(editor, null))
  }
  button.addEventListener('mousedown', (event) => {
    if (event.button !== 0) {
      return
    }
    event.preventDefault()
    if (sourceMode) {
      return
    }
    setEditorFormatPreview(editor, null)
    if (contextMenuSelection) restoreContextSelection(contextMenuSelection)
    if (command === 'formatPainter') {
      if (contextMenuSelection) restoreContextSelection(contextMenuSelection)
      if (interactions.state().formatPainterArmed) interactions.cancel()
      else interactions.arm()
      contextMenuSelection = null
      updateFormatPainterCursor()
      hideFormatMenu()
      sendEditorState()
      return
    }
    const applyToBlock = command === 'toggleBold' || command === 'toggleItalic'
      || command === 'toggleUnderline' || command === 'toggleStrike' || command === 'toggleHighlight'
    const success = executeEditorCommand(editor, command, undefined, undefined, applyToBlock)
    if (success) {
      contextMenuSelection = null
      contextMenuCommandCommitted = true
    }
    hideFormatMenu()
    sendEditorState()
  })
}

for (const entry of formatButtons) {
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'format-menu-button'
  button.dataset.command = entry.command
  button.innerHTML = entry.content
  button.setAttribute('aria-label', entry.label)
  attachFormatCommand(button, entry.command)
  formatButtonElements.push(button)
  formatMenu.appendChild(button)
}

// 标题场景下的垂直分割线 + “标+ / 标-” 按钮
const formatSeparator = document.createElement('div')
formatSeparator.className = 'format-menu-separator'
formatSeparator.hidden = true
formatMenu.appendChild(formatSeparator)

function createHeadingButton(command: string): HTMLButtonElement {
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'format-menu-button format-menu-heading-button'
  button.dataset.command = command
  button.hidden = true
  attachFormatCommand(button, command)
  formatMenu.appendChild(button)
  return button
}

const promoteHeadingButton = createHeadingButton('promoteHeading')
const demoteHeadingButton = createHeadingButton('demoteHeading')
const headingButtonElements = [promoteHeadingButton, demoteHeadingButton]

const clearFormatSeparator = document.createElement('div')
clearFormatSeparator.className = 'format-menu-separator'
formatMenu.appendChild(clearFormatSeparator)

const formatPainterButton = document.createElement('button')
formatPainterButton.type = 'button'
formatPainterButton.className = 'format-menu-button'
formatPainterButton.dataset.command = 'formatPainter'
formatPainterButton.innerHTML =
  '<svg class="format-menu-glyph-svg" viewBox="0 0 16 16" aria-hidden="true"><path d="M13.7 1.6c.5.5.5 1.3 0 1.8l-4.9 4.9-1.7-1.7 4.9-4.9c.5-.5 1.3-.5 1.7 0ZM6.3 7.2l1.9 1.9-.6.6c-.3.3-.4.6-.4 1-.05 1.4-1.1 2.6-2.5 2.8-1.2.2-2.5-.05-3.5-.75.9-.3 1.5-.9 1.75-1.8.25-1 .9-1.75 1.9-2.05.5-.15 1-.05 1.45.25Z"/><path d="M2.2 13.2c.5.35 1.15.5 1.75.4" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/></svg>'
formatPainterButton.setAttribute('aria-label', 'Format painter')
formatPainterButton.title = 'Format painter'
attachFormatCommand(formatPainterButton, 'formatPainter')
formatMenu.appendChild(formatPainterButton)

const clearFormatButton = document.createElement('button')
clearFormatButton.type = 'button'
clearFormatButton.className = 'format-menu-button'
clearFormatButton.dataset.command = 'clearFormat'
clearFormatButton.innerHTML =
  '<svg class="format-menu-glyph-svg" viewBox="0 0 16 16" aria-hidden="true"><path d="M8.9 2.3c.45-.45 1.15-.45 1.6 0l2.9 2.9c.45.45.45 1.15 0 1.6l-5.4 5.4c-.3.3-.7.45-1.1.45H4.3L2 10.4c-.45-.45-.45-1.15 0-1.6L8.9 2.3Zm-.8 2 3.3 3.3 1.6-1.6-3.3-3.3-1.6 1.6Z"/><path d="M4.2 14h9.6c.4 0 .7.3.7.7s-.3.7-.7.7H4.2c-.4 0-.7-.3-.7-.7s.3-.7.7-.7Z"/></svg>'
clearFormatButton.setAttribute('aria-label', 'Clear formatting')
clearFormatButton.title = 'Clear formatting'
attachFormatCommand(clearFormatButton, 'clearFormat')
formatMenu.appendChild(clearFormatButton)

// macOS 的快捷行属于 NSMenu，不再安装独立网页浮层；Windows 保留原入口。
if (!usesNativeFormatMenu) document.body.appendChild(formatMenu)

function parseCssColor(value: string): [number, number, number] | null {
  const hex = value.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i)
  if (hex) {
    const raw = hex[1]!
    const expanded = raw.length === 3 ? raw.split('').map((c) => c + c).join('') : raw
    return [
      parseInt(expanded.slice(0, 2), 16),
      parseInt(expanded.slice(2, 4), 16),
      parseInt(expanded.slice(4, 6), 16),
    ]
  }
  const rgb = value.match(/rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)/i)
  if (rgb) {
    return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])]
  }
  return null
}

function isDarkTheme(): boolean {
  const value = getComputedStyle(document.documentElement).getPropertyValue('--bg-primary').trim()
  const rgb = parseCssColor(value)
  if (!rgb) {
    return false
  }
  const luminance = (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]) / 255
  return luminance < 0.5
}

function syncThemeModeClass(): void {
  document.body.classList.toggle('markleaf-theme-dark', isDarkTheme())
}

function syncThemeSurface(): void {
  const background = getComputedStyle(document.documentElement).getPropertyValue('--bg-primary').trim()
  if (!background) return
  const dark = isDarkTheme()
  document.documentElement.style.colorScheme = dark ? 'dark' : 'light'
  document.body.style.backgroundColor = background
  editorMount.style.backgroundColor = background
  sourceMount.style.backgroundColor = background
}

let formatMenuHideTimer = 0

function showFormatMenu(
  clientX: number,
  clientY: number,
  state: ReturnType<typeof getEditorCommandPresentation>,
): void {
  window.clearTimeout(formatMenuHideTimer)
  formatMenu.classList.toggle('format-menu-dark', isDarkTheme())
  formatMenu.style.left = `${clientX}px`
  formatMenu.style.top = `${clientY}px`
  formatMenu.hidden = false
  void formatMenu.offsetWidth
  formatMenu.classList.add('format-menu-visible')

  for (const button of [...formatButtonElements, ...headingButtonElements, formatPainterButton, clearFormatButton]) {
    const action = state.actions[button.dataset.command ?? '']
    button.classList.toggle('format-menu-button-active', action?.checked === true)
    // Keep the toolbar clickable when a host supplies an older/incomplete
    // command-state payload; only an explicitly disabled action is disabled.
    button.disabled = action?.enabled === false
  }
  const isHeading = state.headingLevel !== null
  formatSeparator.hidden = !isHeading
  for (const button of headingButtonElements) button.hidden = !isHeading

}

function hideFormatMenu(): void {
  setEditorFormatPreview(editor, null)
  if (formatMenu.hidden) {
    return
  }
  formatMenu.classList.remove('format-menu-visible')
  window.clearTimeout(formatMenuHideTimer)
  formatMenuHideTimer = window.setTimeout(() => {
    formatMenu.hidden = true
  }, 160)
}

function endContextMenuSession(restoreSelection = true): void {
  hideFormatMenu()
  delete editor.view.dom.dataset.markleafPreserveSelection
    if (restoreSelection && contextMenuSelection && !contextMenuCommandCommitted) {
      restoreContextSelection(contextMenuSelection)
    }
  contextMenuSelection = null
  contextMenuCommandCommitted = false
  activeMenuSessionId = null
}

// 最近一次选择手势来源：工具条只在长按/双击产生的选择上显示，
// 单点（公式/表格节点选中、caret 放置）不弹。
let lastSelectionGesture: 'none' | 'tap' | 'longpress' | 'doubletap' = 'none'

editorMount.addEventListener('pointerdown', () => {
  lastSelectionGesture = 'tap'
})

// Android 触屏：双击 = 选词 + 上下文菜单（对齐 iOS 双击选词与 iPad 指针菜单的
// 复合语义）。preventDefault 抑制 Chromium 原生选词，改用编辑器主题化选区。
editorMount.addEventListener('dblclick', (event) => {
  if (!isAndroidHost) {
    return
  }
  lastSelectionGesture = 'doubletap'
  event.preventDefault()
  const resolved = editor.view.posAtCoords({ left: event.clientX, top: event.clientY })
  if (!resolved) {
    return
  }
  selectEditorContextAt(editor, { left: event.clientX, top: event.clientY })
  editor.commands.focus()
  contextMenuSelection = editor.state.selection.toJSON()
  contextMenuCommandCommitted = false
  editor.view.dom.dataset.markleafPreserveSelection = '1'
  sendEditorState()
  send('contextMenuRequested', {
    menuSessionId: beginContextMenuSession(),
    clientX: event.clientX,
    clientY: event.clientY,
    menuHeight: 0,
    canStartFormatPainter: interactions.state().canStartFormatPainter,
    formatPainterArmed: !sourceMode && interactions.state().formatPainterArmed,
    readOnly,
  })
})

editorMount.addEventListener('contextmenu', (event) => {
  // Android 触屏：保留 Chromium 原生行为——长按/双击选择文字时由系统弹出
  // 原生选择工具条（ActionMode）。preventDefault 会抑制该工具条，故提前返回，
  // 也不做选区准备流（长按=纯选择，对齐 iOS 文本交互惯例）。长按手势来源
  // 在此记录，供工具条可见性判断。
  if (isAndroidHost) {
    lastSelectionGesture = 'longpress'
    // 原子块（公式/mermaid）：长按接管为节点选区。preventDefault 阻止
    // Chromium 在 SVG/KaTeX 文本上的原生选字——该 DOM 选区映射不回
    // ProseMirror，会把光标重置到文档起点并跳滚到顶部。
    const atomTarget = event.target instanceof Element
      ? event.target.closest<HTMLElement>('.markleaf-math, .markleaf-mermaid')
      : null
    if (atomTarget && editorMount.contains(atomTarget)) {
      event.preventDefault()
      selectEditorContextAt(editor, { left: event.clientX, top: event.clientY })
      // 不调用 focus()：会拉起输入法压缩窗口，把工具条顶走；
      // 工具条命令经桥接执行，无需 DOM 焦点
      sendEditorState()
    }
    return
  }
  const documentBounds = editor.view.dom.getBoundingClientRect()
  const outsideDocument = event.clientX < documentBounds.left
    || event.clientX > documentBounds.right
    || event.clientY < documentBounds.top
    || event.clientY > documentBounds.bottom
  if (outsideDocument) {
    hideFormatMenu()
    send('contextMenuRequested', {
      menuSessionId: beginContextMenuSession(),
      clientX: event.clientX,
      clientY: event.clientY,
      menuHeight: 0,
      canStartFormatPainter: false,
      formatPainterArmed: false,
      readOnly,
      outsideDocument: true,
    })
    return
  }
  const resolved = editor.view.posAtCoords({ left: event.clientX, top: event.clientY })
  const previousSelection = selectionBeforeContextMenu
  const shouldPreserveSelection = Boolean(
    previousSelection
    && resolved
    && resolved.pos >= previousSelection.from
    && resolved.pos <= previousSelection.to,
  )
  // 组字期间右键：选区准备流（setTextSelection/focus 的 dispatch）会与
  // WebKit 的 marked text 提交竞争，把拼音串重复写进正文。此时不动选区，
  // 菜单按当前 PM 选区弹出。
  if (!editor.view.composing) {
    if (shouldPreserveSelection && previousSelection) {
      restoreContextSelection(previousSelection)
    } else {
      selectEditorContextAt(editor, { left: event.clientX, top: event.clientY })
    }
    selectionBeforeContextMenu = null
    editor.commands.focus()
  }
  contextMenuSelection = editor.state.selection.toJSON()
  contextMenuCommandCommitted = false
  // 原生菜单弹出会夺走 WebView 焦点触发 blur；标记期间保留选区，
  // 避免主题化选区高亮被 blur 处理器塌缩（菜单关闭时由 hideFormatMenu 清除）。
  editor.view.dom.dataset.markleafPreserveSelection = '1'
  sendEditorState()
  const state = getEditorCommandPresentation(editor, { readOnly, sourceMode, documentType }, interactions.state())
  const showFormat = !usesNativeFormatMenu && frontendFormatMenuEnabled && state.actions.toggleBold?.enabled === true
  if (showFormat) {
    showFormatMenu(event.clientX, event.clientY, state)
  } else {
    hideFormatMenu()
  }
  send('contextMenuRequested', {
    menuSessionId: beginContextMenuSession(),
    clientX: event.clientX,
    clientY: event.clientY,
    menuHeight: showFormat ? formatMenu.offsetHeight : 0,
    canStartFormatPainter: interactions.state().canStartFormatPainter,
    formatPainterArmed: !sourceMode && interactions.state().formatPainterArmed,
    readOnly,
  })
})


sourceMount.addEventListener('contextmenu', (event) => {
  if (isAndroidHost) {
    return
  }
  event.preventDefault()
  sourceEditor?.focus()
  sendEditorState()
  send('contextMenuRequested', {
    menuSessionId: beginContextMenuSession(),
    clientX: event.clientX,
    clientY: event.clientY,
    canStartFormatPainter: false,
    formatPainterArmed: false,
    readOnly,
    sourceMode: true,
    expandedSource: false,
  })
})

editorMount.addEventListener('dragover', (event) => {
  if (event.dataTransfer?.types.includes('Files')) {
    event.preventDefault()
    event.dataTransfer.dropEffect = 'copy'
  }
})

editorMount.addEventListener('drop', (event) => {
  const files = Array.from(event.dataTransfer?.files ?? []).slice(0, 32)
  if (files.length > 0) {
    event.preventDefault()
    event.stopPropagation()
    sendWithAdditionalObjects('dropFiles', {
      count: files.length,
      clientX: event.clientX,
      clientY: event.clientY,
    }, files)
  }
})

function handleVisualEditorPaste(event: ClipboardEvent): boolean {
  const clipboard = event.clipboardData
  if (Array.from(clipboard?.items ?? []).some((item) => item.type.startsWith('image/'))) {
    send('pasteImage', {})
    return true
  }
  if (readOnly || sourceMode || !clipboard) return false
  const plainText = clipboard.getData('text/plain')
  const html = clipboard.getData('text/html')
  if (!shouldParsePastedTextAsMarkdown(editor, plainText, html)) return false
  return pasteMarkdownText(editor, plainText)
}

async function handleMessage(value: unknown): Promise<void> {
  if (!isHostMessage(value)) {
    send('error', { message: 'Invalid host message.' })
    return
  }

  const message: HostMessage = value

  // 文档尚未加载时，宿主的会话 documentId 还是随机占位值，与前端不一致；
  // 此时 applyStyles/setAutoHideScrollbar 等文档无关的偏好推送必须放行。
    if (message.type !== 'loadDocument' && message.type !== 'setDocumentType' && message.type !== 'applyStyles' && message.type !== 'localizeFindBar' && message.type !== 'refreshOutline' && message.type !== 'setCodeFormatterSettings'
      && documentLoaded && message.documentId !== documentId) {
      console.warn('[hostmsg] dropped: documentId mismatch, msg:', message.documentId, 'front:', documentId)
      return
  }

  switch (message.type) {
    case 'localizeFindBar': {
      const payload = message.payload as Record<string, string>
      if (payload) applyFindBarLocalization(payload)
      break
    }
    case 'applyStyles': {
      const payload = message.payload as {
        baseCss?: unknown
        colorThemeCss?: unknown
        styles?: unknown
        activeStyle?: unknown
        frontendFormatMenu?: unknown
      }
      if (typeof payload?.frontendFormatMenu === 'boolean') {
        frontendFormatMenuEnabled = payload.frontendFormatMenu
      }
      if (typeof payload?.baseCss === 'string') baseCss = payload.baseCss
      if (Array.isArray(payload?.styles)) {
        styleCatalog = payload.styles.filter((s): s is { id: string; css: string; dependsOn?: string } =>
          typeof s === 'object'
          && s !== null
          && typeof (s as { id?: unknown }).id === 'string'
          && typeof (s as { css?: unknown }).css === 'string')
      }
      // 注入顺序即 DOM 中优先级：base < 颜色主题 < 排版样式
      injectStyleSheet('markleaf-base-style', baseCss)
      if (typeof payload?.colorThemeCss === 'string') {
        injectStyleSheet('markleaf-color-theme', payload.colorThemeCss)
      }
      for (const style of styleCatalog) {
        injectStyleSheet(`markleaf-style-${style.id}`, style.css)
      }
      applyMarkleafStyle(typeof payload?.activeStyle === 'string' ? payload.activeStyle : 'serif')
      syncThemeModeClass()
      syncThemeSurface()
      window.__markleafClearStartupBackground?.()
      send('stylesApplied')
      break
    }
    case 'loadDocument': {
      outlineJump = undefined
      try {
        interactions.cancel()
      updateFormatPainterCursor()
      const payload = message.payload as {
        markdown?: unknown
        documentType?: unknown
        readOnly?: unknown
        initialDirty?: unknown
        savedMarkdown?: unknown
        sourceMode?: unknown
        visualSelection?: { from?: unknown; to?: unknown }
        sourceSelection?: { from?: unknown; to?: unknown }
        scrollTop?: unknown
        readingAnchor?: unknown
        restoreViewState?: unknown
      }
      if (typeof payload?.markdown !== 'string') {
        send('error', { message: 'loadDocument requires a markdown string.' }, message.requestId)
        return
      }
      documentId = message.documentId
      documentLoaded = true
      revision = message.revision
      savedMarkdown = payload.markdown
      reportedContentDirty = false
      documentType = isPlainTextDocumentType(payload?.documentType) ? 'plainText' : 'markdown'
      readOnly = payload?.readOnly === true
      const restoreViewState = payload?.restoreViewState !== false
      suppressUpdate = true
      detachSourceScrollbarOverlay()
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
      sourceEditor?.destroy()
      sourceEditor = null
      if (documentType === 'plainText' || payload.sourceMode === true) {
        sourceMode = true
        sourceMount.hidden = false
        editorMount.hidden = true
        sourceEditor = new SourceEditor(sourceMount, payload.markdown, markSourceChanged, sourceIndentWidth, readOnly, requestUnsafeEmphasisResolution, documentType !== 'plainText', sendSourceSelection, isAndroidHost)
        attachSourceScrollbarOverlay()
        if (restoreViewState && typeof payload.sourceSelection?.from === 'number' && typeof payload.sourceSelection?.to === 'number') {
          sourceEditor.setSelection(payload.sourceSelection.from, payload.sourceSelection.to)
        } else {
          sourceEditor.setSelection(0, 0)
        }
      } else {
        sourceMode = false
        sourceMount.hidden = true
        editorMount.hidden = false
        const visualSelection = typeof payload.visualSelection?.from === 'number'
          && typeof payload.visualSelection?.to === 'number'
          ? { from: payload.visualSelection.from, to: payload.visualSelection.to }
          : null
        editor = replaceEditorDocument(
          editor,
          editorMount,
          payload.markdown,
          readOnly,
          editorCreationOptions,
        )
        bindEditorEvents(editor)
        if (editorFocusMode) setEditorFocusMode(editor, true)
        updateEditorTypewriterMode(false)
        updateEditorFocusLine()
        ensureBlockHandleOverlay()
        if (restoreViewState && visualSelection) {
          // Restore the logical selection without focusing or scrolling it into
          // view. The document's saved scroll position is independent from the
          // caret and remains authoritative when switching tabs.
          const from = Math.max(0, Math.min(visualSelection.from, editor.state.doc.content.size))
          const to = Math.max(0, Math.min(visualSelection.to, editor.state.doc.content.size))
          editor.commands.setTextSelection({ from, to })
        } else {
          editor.view.dispatch(editor.state.tr.setSelection(Selection.atStart(editor.state.doc)))
        }
        lastVisualSelection = captureVisualSelection(editor)
      }
      suppressUpdate = false
      updateCaretVisibility()
      savedMarkdown = typeof payload.savedMarkdown === 'string' ? payload.savedMarkdown
        : payload.initialDirty === true ? null : getActiveMarkdown()
      send('documentLoaded', undefined, message.requestId)
      console.log('[loadDocument] done')
      if (payload.initialDirty === true) {
        reportedContentDirty = true
        send('dirtyChanged', { dirty: true })
      }
      const readingAnchor = isReadingAnchorInput(payload.readingAnchor)
        ? normalizeReadingAnchor(payload.readingAnchor)
        : null
      restoreEditorScrollTopAfterLayout(
        restoreViewState ? payload.scrollTop : 0,
        restoreViewState ? readingAnchor : null,
      )
      updateBlockHandleOverlay()
      sendOutline()
      updateTypographyProjection()
      sendEditorState()
      sendOutlineSelectionFromCursor()
      break
    } catch (error) {
      console.error('[loadDocument] THREW:', error)
    }
    }
    case 'restoreViewport': {
      if (!documentLoaded || !isRestoreViewportPayload(message.payload)) break
      const payload = message.payload
      if (payload.selection) {
        if (sourceMode) sourceEditor?.setSelection(payload.selection.from, payload.selection.to)
        else restoreVisualSelection(editor, payload.selection)
      }
      if (typeof payload.scrollTop === 'number' && payload.scrollTop >= 0) {
        if (sourceMode) sourceEditor?.setScrollTop(payload.scrollTop)
        else restoreEditorScrollTop(payload.scrollTop)
      }
      if (isReadingAnchorInput(payload.readingAnchor)) {
        restoreReadingAnchorAfterLayout(normalizeReadingAnchor(payload.readingAnchor))
      }
      break
    }
    case 'setDocumentType': {
      outlineJump = undefined
      const payload = message.payload as { documentType?: unknown }
      const nextType = isPlainTextDocumentType(payload?.documentType) ? 'plainText' : 'markdown'
      if (nextType === documentType) break
      const markdown = getActiveMarkdown()
      interactions.cancel()
      updateFormatPainterCursor()
      suppressUpdate = true
      detachSourceScrollbarOverlay()
      sourceEditor?.destroy()
      sourceEditor = null
      documentType = nextType
      if (nextType === 'plainText') {
        sourceMode = true
        sourceMount.hidden = false
        editorMount.hidden = true
        sourceEditor = new SourceEditor(sourceMount, markdown, markSourceChanged, sourceIndentWidth, readOnly, requestUnsafeEmphasisResolution, false, sendSourceSelection)
        attachSourceScrollbarOverlay()
      } else {
        sourceMode = false
        sourceMount.hidden = true
        editorMount.hidden = false
        editor = replaceEditorDocument(
          editor,
          editorMount,
          markdown,
          readOnly,
          editorCreationOptions,
        )
        bindEditorEvents(editor)
        if (editorFocusMode) setEditorFocusMode(editor, true)
        updateEditorTypewriterMode()
        updateEditorFocusLine()
        ensureBlockHandleOverlay()
        resetEditorViewport(editor, editorMount)
        lastVisualSelection = captureVisualSelection(editor)
      }
      suppressUpdate = false
      updateCaretVisibility()
      updateBlockHandleOverlay()
      updateTypographyProjection()
      sendEditorState()
      sendOutline()
      sendOutlineSelectionFromCursor()
      break
    }
    case 'requestSnapshot':
      send('snapshot', {
        markdown: getActiveMarkdown(),
        savedMarkdown,
        sourceMode,
        scrollTop: getEditorScrollTop(),
        readingAnchor: captureReadingAnchor(),
      }, message.requestId)
      break
    case 'markSaved': {
      const payload = message.payload as { markdown?: unknown }
      if (typeof payload?.markdown !== 'string') break
      savedMarkdown = payload.markdown
      sendDirtyState(true)
      break
    }
    case 'unsafeEmphasisResponse': {
      const payload = message.payload as { action?: unknown }
      if (message.requestId && (payload?.action === 'literal' || payload?.action === 'html')) {
        sourceEditor?.resolveUnsafeEmphasis(message.requestId, payload.action)
      }
      break
    }
    case 'refreshOutline': {
      if (!documentLoaded) break
      sendOutline()
      if (message.requestId) send('commandResult', { success: true }, message.requestId)
      break
    }
    case 'setCodeFormatterSettings': {
      const payload = message.payload as { languages?: unknown }
      externalFormatterLanguages = Array.isArray(payload?.languages)
        ? payload.languages.filter((language): language is string => typeof language === 'string')
        : []
      setExternalCodeFormatter({
        languages: externalFormatterLanguages,
        supportsSelectionLineRanges: true,
        selectionLineRangeLanguages: ['java'],
        format: (code, language, selection) => new Promise((resolve, reject) => {
          const requestId = crypto.randomUUID()
          const timeout = window.setTimeout(() => {
            pendingExternalCodeFormats.delete(requestId)
            reject(new Error('formatter host unavailable'))
          }, 15000)
          pendingExternalCodeFormats.set(requestId, result => {
            window.clearTimeout(timeout)
            resolve(result)
          })
          send('codeFormatRequested', selection ? { code, language, ...selection } : { code, language }, requestId)
        }),
      })
      sendCommandState()
      if (message.requestId) send('commandResult', { success: true }, message.requestId)
      break
    }
    case 'codeFormatResult': {
      const payload = message.payload as CodeFormatResult
      if (message.requestId) pendingExternalCodeFormats.get(message.requestId)?.(payload)
      pendingExternalCodeFormats.delete(message.requestId ?? '')
      break
    }
    case 'command': {
      const payload = message.payload as {
        command?: unknown
        text?: unknown
        html?: unknown
        clientX?: unknown
        clientY?: unknown
        menuSessionId?: unknown
        refocusEditor?: unknown
      }
      if (typeof payload?.command === 'string') {
        if (payload.menuSessionId != null && payload.menuSessionId !== activeMenuSessionId) {
          if (message.requestId) send('commandResult', { success: false }, message.requestId)
          break
        }
        if (!isHostCommandAllowed(payload.command, { readOnly, documentType })) {
          if (message.requestId) send('commandResult', { success: false }, message.requestId)
          break
        }
        if (payload.command === 'clearAllTableLayouts') {
          const targeted = documentLoaded && payload.text === documentId && !readOnly && documentType === 'markdown'
          const success = targeted && (sourceMode && sourceEditor ? sourceEditor.clearTableLayouts() : clearAllTableLayouts(editor))
          if (message.requestId) send('commandResult', { success }, message.requestId)
          break
        }
        if (payload.command === 'toggleSourceMode') {
          setSourceMode(!sourceMode)
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setEditorFocusMode') {
          editorFocusMode = payload.text === '1'
          if (!sourceMode) setEditorFocusMode(editor, editorFocusMode)
          updateEditorFocusLine()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setEditorTypewriterMode') {
          editorTypewriterMode = payload.text === '1'
          updateEditorTypewriterMode()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'hideFormatMenu') {
          endContextMenuSession()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'endContextMenu') {
          endContextMenuSession()
          if (payload.refocusEditor === true) {
            if (sourceMode) sourceEditor?.focus()
            else editor.view.focus()
          }
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'previewFormat') {
          const previewCommand = typeof payload.text === 'string' && payload.text.length > 0
            ? payload.text
            : null
          setEditorFormatPreview(editor, previewCommand)
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'formatCodeBlock' && contextMenuSelection) {
          restoreContextSelection(contextMenuSelection)
        }
        if (payload.command === 'setStyle') {
          applyMarkleafStyle(typeof payload.text === 'string' ? payload.text : 'serif')
          syncThemeModeClass()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setSourceSelection') {
          const parts = String(payload.text ?? '').split(',').map(Number)
          const from = parts[0] ?? NaN
          if (Number.isFinite(from)) {
            const to = parts.length >= 2 && Number.isFinite(parts[1]) ? parts[1]! : from
            sourceEditor?.setSelection(from, to)
          }
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'findText' || payload.command === 'findNext' || payload.command === 'findPrev') {
          // text: query\tcase\twhole（findText 额外带方向）；findNext/findPrev 沿用当前状态
          if (typeof payload.text === 'string') {
            const parts = payload.text.split('\t')
            findQuery = parts[0] ?? ''
            findCaseSensitive = parts[1] === '1'
            findWholeWord = parts[2] === '1'
          }
          updateFindResult(payload.command === 'findPrev')
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'replaceOne' || payload.command === 'replaceAll') {
          const parts = String(payload.text ?? '').split('\t')
          findQuery = parts[0] ?? ''
          findReplace = parts[1] ?? ''
          findCaseSensitive = parts[2] === '1'
          findWholeWord = parts[3] === '1'
          if (payload.command === 'replaceOne') replaceCurrent()
          else replaceEveryMatch()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'findClose') {
          closeFind()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setLanguage') {
          if (typeof payload.text === 'string') setMarkleafLanguage(payload.text)
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setSourceIndent') {
          const width = Number(payload.text) || 2
          sourceIndentWidth = Math.max(1, Math.min(8, Math.round(width)))
          sourceEditor?.setIndentWidth(sourceIndentWidth)
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setAutoConvertUnsafeEmphasis') {
          autoConvertUnsafeEmphasis = payload.text !== '0'
          setAutoConvertUnsafeEmphasis(autoConvertUnsafeEmphasis)
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setMarkdownEditingSettings') {
          try {
            setMarkdownEditingSettings(JSON.parse(String(payload.text ?? '{}')))
          }
          catch {
            setMarkdownEditingSettings({})
          }
          // Spell-check decorations are view state, so refresh them after the
          // preference value changes without creating an undoable document step.
          editor.view.dispatch(editor.state.tr.setMeta('addToHistory', false))
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setTypographyProjection') {
          const command = parseTypographyProjectionCommand(payload)
          if (command) {
            typographyProjectionPreferred = command.enabled
            updateTypographyProjection()
            if (message.requestId) send('commandResult', { success: true }, message.requestId)
            break
          }
        }
        if (payload.command === 'setAutoHideScrollbar') {
          applyAutoHideScrollbar(payload.text === '1')
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setReadOnly') {
          setReadOnly(payload.text === '1')
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setCodeHighlightVisible') {
          // Returning from source mode replaces the visual editor instance.
          editorCreationOptions.codeHighlightVisible = payload.text === '1'
          if (!sourceMode) setCodeHighlightVisible(editor, editorCreationOptions.codeHighlightVisible)
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'setBlockHandleVisible') {
          setBlockHandleVisible(editor, payload.text === '1')
          updateBlockHandleOverlay()
          if (message.requestId) send('commandResult', { success: true }, message.requestId)
          break
        }
        if (payload.command === 'exportSelection') {
          send('selectionExport', getSelectionExport(), message.requestId)
          break
        }
        if (payload.command === 'openLink') {
          const href = payload.text
          if (typeof href === 'string' && getEditorCommandPresentation(editor, { readOnly, sourceMode, documentType }).actions.openLink?.enabled) {
            if (href.startsWith('#')) scrollToHeadingAnchor(editor, href)
            else send('openLink', { url: href })
          }
          break
        }
        if (payload.command === 'exportMermaidImage') {
          void handleMermaidImageExport(message, format => {
            if (sourceMode || !editor) throw new Error('Select one rendered diagram')
            return exportSelectedMermaidImage(editor, format)
          }, postToHost)
          break
        }
        if (payload.command === 'formatPainter') {
          let success = false
          if (sourceMode) {
            success = false
          } else if (interactions.state().formatPainterArmed) {
            // 再次点击 = 关闭（对齐 Word 的切换语义）。
            interactions.cancel()
            success = true
          } else {
            success = interactions.arm()
          }
          updateFormatPainterCursor()
          if (message.requestId) send('commandResult', { success }, message.requestId)
          sendEditorState()
          break
        }
        if (payload.command === 'formatPainterArm') {
          let success = false
          if (!sourceMode) {
            if (contextMenuSelection) restoreContextSelection(contextMenuSelection)
            success = interactions.arm()
          }
          contextMenuSelection = null
          updateFormatPainterCursor()
          if (message.requestId) send('commandResult', { success }, message.requestId)
          sendEditorState()
          break
        }
        if (payload.command === 'formatPainterApply') {
          const success = interactions.apply()
          updateFormatPainterCursor()
          if (message.requestId) send('commandResult', { success }, message.requestId)
          sendEditorState()
          break
        }
        if (payload.command === 'exportDocument') {
          if (typeof payload.text === 'string') {
            let options: {
              format?: unknown
              style?: unknown
              header?: unknown
              footer?: unknown
              fontSize?: unknown
              lineHeight?: unknown
              maxWidth?: unknown
              visualCjkAutoSpacing?: unknown
              colorSchemeCss?: unknown
              title?: unknown
              webTitle?: unknown
              keepTablesTogether?: unknown
              keepHeadingsWithNextBlock?: unknown
            }
            try { options = JSON.parse(payload.text) as Record<string, unknown> } catch { break }
            const style = typeof options.style === 'string' ? options.style : 'serif'
            const format = typeof options.format === 'string' ? options.format : 'html'
            const header = typeof options.header === 'string' ? options.header : ''
            const footer = typeof options.footer === 'string' ? options.footer : ''
            const fontSize = typeof options.fontSize === 'number' ? options.fontSize : 16
            const lineHeight = typeof options.lineHeight === 'number' ? options.lineHeight : 1.6
            const maxWidth = typeof options.maxWidth === 'number' ? options.maxWidth : 820
            const visualCjkAutoSpacing = typeof options.visualCjkAutoSpacing === 'boolean'
              ? options.visualCjkAutoSpacing
              : true
            const colorSchemeCss = typeof options.colorSchemeCss === 'string' ? options.colorSchemeCss : ''
            const title = typeof options.title === 'string' ? options.title : ''
            const keepTablesTogether = options.keepTablesTogether === true
            const keepHeadingsWithNextBlock = options.keepHeadingsWithNextBlock === true
            const { escapeHtml: escapeExportHtml, generateExportHtml } = await import('@markleaf/editor-core/export')
            let titleSourceHtml: string | undefined
            if (sourceMode && format !== 'image') {
              const snapshot = createEditor(document.createElement('div'), sourceEditor?.getText() ?? '', true, { externalHistory: true })
              try { titleSourceHtml = snapshot.getHTML() } finally { snapshot.destroy() }
            }
            const rawBodyHtml = sourceMode
              ? `<pre><code>${escapeExportHtml(sourceEditor?.getText() ?? '')}</code></pre>`
              : editor.getHTML()
            const resolved = resolveStyle(style)
            const html = await generateExportHtml({
              rawBodyHtml,
              allowTableColumnResize: tableColumnResizePreferred,
              resolved,
              format,
              mermaidTheme: resolveMermaidTheme(resolved.css),
              header,
              footer,
              fontSize,
              lineHeight,
              maxWidth,
              visualCjkAutoSpacing,
              colorSchemeCss,
              baseCss,
              title, titleSourceHtml,
              webTitle: typeof options.webTitle === 'string' ? options.webTitle : '',
              // 宿主专属截图规则：WKWebView 需要滚动范围，WebView2 需要裁剪容器。
              imageCaptureMode: hostCapabilities.imageCaptureMode,
              keepTablesTogether,
              keepHeadingsWithNextBlock,
              editorLoc,
            })
            send('exportContent', { html }, message.requestId)
          }
          break
        }
        const coordinates = typeof payload.clientX === 'number' && typeof payload.clientY === 'number'
          ? { left: payload.clientX, top: payload.clientY }
          : undefined
        const commandText = typeof payload.text === 'string' ? payload.text : undefined
        const commandHtml = typeof payload.html === 'string' ? payload.html : undefined
        const contextSelectionForCommand = contextMenuSelection
        if (contextSelectionForCommand) {
          restoreContextSelection(contextSelectionForCommand)
          setEditorFormatPreview(editor, null)
        }
        if (!sourceMode
          && (payload.command === 'indentListItem' || payload.command === 'outdentListItem')) {
          restoreVisualSelection(editor, lastVisualSelection)
        }
        let commandOutcome: string | undefined
        let commandError: string | undefined
        const success = sourceMode
          ? payload.command === 'undo'
            ? sourceEditor?.undo() ?? false
            : payload.command === 'redo'
              ? sourceEditor?.redo() ?? false
              : payload.command === 'deleteSelection'
            ? sourceEditor?.deleteSelection() ?? false
            : payload.command === 'pasteText' && commandText !== undefined
              ? sourceEditor?.replaceSelection(commandText) ?? false
            // 源码模式一律按字面文本插入：Markdown 与剪贴板内容都不解析语法。
            : (payload.command === 'pasteMarkdown' || payload.command === 'pasteClipboard')
                && commandText !== undefined
              ? (commandOutcome = 'plainText', sourceEditor?.replaceSelection(commandText) ?? false)
            : payload.command === 'insertMermaid'
              ? sourceEditor?.insertMermaidCodeBlock() ?? false
            : payload.command === 'selectAll'
                ? sourceEditor?.selectAll() ?? false
            : payload.command === 'scrollToPosition' && commandText !== undefined
                ? sourceEditor?.gotoSourcePosition(Number(commandText)) ?? false
            : payload.command === 'scrollToSourceHeading' && commandText !== undefined
                ? (() => {
                    const separator = commandText.indexOf('\t')
                    const approximate = separator >= 0 ? Number(commandText.slice(0, separator)) : undefined
                    const headingText = separator >= 0 ? commandText.slice(separator + 1) : commandText
                    return sourceEditor?.gotoSourceHeading(headingText, Number.isFinite(approximate) ? approximate : undefined) ?? false
                  })()
                : false
          : payload.command === 'pasteText' && commandText !== undefined
            ? (() => {
                // 粘贴为纯文本（对齐桌面 pastePlainText）：字面插入，不解析语法。
                const result = pasteMarkdownAsPlainText(editor, commandText)
                commandOutcome = result.outcome
                commandError = result.error
                return result.success
              })()
            : payload.command === 'pasteMarkdown' && commandText !== undefined
            ? (() => {
                const result = pasteMarkdownTextWithResult(editor, commandText)
                commandOutcome = result.outcome
                commandError = result.error
                return result.success
              })()
            : payload.command === 'pasteClipboard'
              ? (() => {
                  // 只在 HTML 可用（如 HTML-only 剪贴板来源）时也走同一策略。
                  const result = pasteClipboardContentWithResult(
                    editor,
                    commandText ?? '',
                    commandHtml ?? '',
                  )
                  commandOutcome = result.outcome
                  commandError = result.error
                  return result.success
                })()
              : executeEditorCommand(
                editor,
                payload.command,
                commandText,
                coordinates,
              )
        if (message.requestId) {
          send('commandResult', { success, outcome: commandOutcome, error: commandError }, message.requestId)
        }
        if (success && (payload.command === 'scrollToPosition' || payload.command === 'scrollToSourceHeading')) {
          outlineJump = sourceMode ? sourceEditor?.view.state.selection.main.from : Number.parseInt(commandText ?? '', 10)
          if (outlineJump !== undefined && Number.isFinite(outlineJump)) sendOutlineSelection(outlineJump)
        }
        if (success && contextSelectionForCommand) {
          contextMenuSelection = null
          contextMenuCommandCommitted = true
        }
        sendEditorState()
      }
      break
    }
  }
}

window.chrome?.webview?.addEventListener('message', (event) => handleMessage(event.data))

window.addEventListener('error', (event) => {
  send('error', { message: event.message || 'Unhandled frontend error.' })
})

window.addEventListener('unhandledrejection', () => {
  send('error', { message: 'Unhandled frontend promise rejection.' })
})

if (isMacHost) {
  // WebKit recognizes the pinch and reports the cumulative scale. Coalesce
  // layout updates to one per frame and always send the last scale on release.
  let pinchFrame = 0
  let queuedPinch: { scale: number; clientX: number; clientY: number } | undefined
  let pinchDocument: string | undefined
  const handlePinch = (event: Event) => {
    if (!event.isTrusted || !('scale' in event) || !('clientX' in event) || !('clientY' in event)) return
    const { scale, clientX, clientY } = event
    if (typeof scale !== 'number' || !Number.isFinite(scale) || scale <= 0) return
    if (typeof clientX !== 'number' || typeof clientY !== 'number') return
    const point = { scale, clientX, clientY }

    if (event.type === 'gesturechange') {
      if (pinchDocument !== documentId) return
      queuedPinch = point
      if (!pinchFrame) {
        pinchFrame = window.requestAnimationFrame(() => {
          pinchFrame = 0
          if (queuedPinch && pinchDocument === documentId) send('pinchZoom', { phase: 'changed', ...queuedPinch })
          queuedPinch = undefined
        })
      }
      return
    }

    window.cancelAnimationFrame(pinchFrame)
    pinchFrame = 0
    queuedPinch = undefined
    if (event.type === 'gesturestart') {
      pinchDocument = documentId
      send('pinchZoom', { phase: 'began', ...point })
    } else {
      if (pinchDocument === documentId) send('pinchZoom', { phase: 'ended', ...point })
      pinchDocument = undefined
    }
  }
  for (const type of ['gesturestart', 'gesturechange', 'gestureend']) {
    window.addEventListener(type, handlePinch, { passive: true })
  }
}

// Windows WebView2 与 Linux WebKitGTK 从前端接管 Ctrl+滚轮；macOS 在 WKWebView
// 子类中原生处理修饰键滚轮，避免全局非 passive 监听器让普通滚动退出 WebKit 异步滚动快路径。
if (hostCapabilities.installsFrontendWheelHandler) {
  window.addEventListener(
    'wheel',
    (event) => {
      if (!event.ctrlKey) {
        return
      }
      event.preventDefault()
      send('zoomWheel', {
        deltaY: event.deltaY,
        clientX: event.clientX,
        clientY: event.clientY,
        source: 'pinch',
      })
    },
    { passive: false },
  )
}

const applyAutoHideScrollbar = readingBehavior.setAutoHideScrollbar

function setReadOnly(enabled: boolean): void {
  if (readOnly === enabled) return
  readOnly = enabled
  if (sourceMode && sourceEditor) sourceEditor.setReadOnly(enabled)
  if (!sourceMode && editor.isEditable === enabled) {
    editor.setEditable(!enabled, false)
  }
  if (!enabled) {
    if (editorFocusMode && !sourceMode) setEditorFocusMode(editor, true)
    readingBehavior.setTypewriter(
      editorTypewriterMode && !sourceMode,
      false,
    )
  }
  updateCaretVisibility()
  updateBlockHandleOverlay()
  sendEditorState()
}

let markleafLanguage = 'zh-Hans'

// 查找状态：由原生查找面板（FindPanelController）通过命令驱动
let findQuery = ''
let findReplace = ''
let findCaseSensitive = false
let findWholeWord = false

function injectStyleSheet(id: string, css: string): void {
  let style = document.getElementById(id) as HTMLStyleElement | null
  if (!style) {
    style = document.createElement('style')
    style.id = id
    document.head.appendChild(style)
  }
  style.textContent = css
}

function setMarkleafLanguage(lang: string): void {
  markleafLanguage = normalizeSharedEditorLanguage(lang)
  const strings = sharedEditorStrings(markleafLanguage, hostCapabilities.primaryActivationModifier)
  setBlockTypeLabels(strings)
  blockHandleButton.setAttribute('aria-label', strings.blockHandleAria)
  setEditorSharedStrings(strings)
  setMermaidStrings(strings)
  editor.view.dispatch(editor.state.tr.setMeta('addToHistory', false))
}

setMarkleafLanguage(markleafLanguage)
const mermaidRendered = () => { if (documentLoaded) sendCommandState() }
window.addEventListener('markleaf-mermaid-rendered', mermaidRendered)
window.addEventListener('unload', () => window.removeEventListener('markleaf-mermaid-rendered', mermaidRendered), { once: true })
send('ready')

;(window as any).__markleaf_tab__ = (shift = false) => {
  if (sourceEditor) {
    shift ? sourceEditor.insertShiftTab() : sourceEditor.insertTab()
    return
  }
  const command = shift ? 'outdentListItem' : 'indentListItem'
  executeEditorCommand(editor, command)
  lastVisualSelection = captureVisualSelection(editor)
  sendEditorState()
}

const resolveStyle = (styleId: string) => resolveTypographyStyle(styleId, styleCatalog)

function applyMarkleafStyle(styleId: string): void {
  const resolved = resolveStyle(styleId)
  const toRemove = Array.from(editorMount.classList).filter((cls) => cls.startsWith('markleaf-style-'))
  editorMount.classList.remove(...toRemove)
  if (resolved.rootClass) {
    for (const cls of resolved.rootClass.split(' ')) {
      editorMount.classList.add(cls)
    }
  }
  // Mermaid measures text while rendering. Re-render after a typography
  // switch so its SVG dimensions use the newly active document font.
  rerenderMermaidElements(editorMount)
}
