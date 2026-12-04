import { isReadingAnchorInput } from '@markleaf/editor-core'

export const protocolVersion = 1
// Documents are sent as a single host message. Keep enough headroom for
// ordinary multi-megabyte text files plus JSON framing and escaping.
export const maximumMessageBytes = 16 * 1024 * 1024

export type HostMessage = {
  protocolVersion: number
  type: 'loadDocument' | 'setDocumentType' | 'requestSnapshot' | 'command' | 'applyStyles' | 'localizeFindBar' | 'unsafeEmphasisResponse' | 'restoreViewport' | 'markSaved' | 'refreshOutline' | 'setCodeFormatterSettings' | 'codeFormatResult'
  requestId?: string
  documentId: string
  revision: number
  payload?: unknown
}

export type EditorMessage = {
  protocolVersion: number
  type:
    | 'ready'
    | 'stylesApplied'
    | 'documentLoaded'
    | 'commandResult'
    | 'dirtyChanged'
    | 'snapshot'
    | 'selectionChanged'
    | 'commandStateChanged'
    | 'editorStatusChanged'
    | 'contextMenuRequested'
    | 'blockMenuRequested'
    | 'codeBlockLanguageRequested'
    | 'copyCodeBlockRequested'
    | 'outlineChanged'
    | 'outlineSelectionChanged'
    | 'requestSave'
    | 'openLink'
    | 'dropFiles'
    | 'pasteImage'
    | 'findResult'
    | 'selectionExport'
    | 'mermaidImageExport'
    | 'exportContent'
    | 'zoomWheel'
    | 'pinchZoom'
    | 'unsafeEmphasisRequested'
    | 'typographyProjectionChanged'
    | 'typographyTrace'
    | 'footnoteDefinitionMissing'
    | 'footnoteReferenceMissing'
    | 'codeFormatRequested'
    | 'codeFormatResult'
    | 'debugLog'
    | 'error'
  requestId?: string
  documentId: string
  revision: number
  payload?: unknown
}

declare global {
  interface Window {
    /** Opt-in developer diagnostics, set before editor initialization. */
    __markleafTypographyTrace?: boolean
    chrome?: {
      webview?: {
        hostPlatform?: 'macOS' | 'Windows' | 'Android' | 'Linux'
        postMessage(message: EditorMessage): void
        postMessageWithAdditionalObjects?(message: EditorMessage, additionalObjects: object[]): void
        addEventListener(
          type: 'message',
          listener: (event: MessageEvent<HostMessage>) => void,
        ): void
      }
    }
  }
}

export function postToHost(message: EditorMessage): void {
  window.chrome?.webview?.postMessage(message)
}

export function postToHostWithAdditionalObjects(message: EditorMessage, additionalObjects: object[]): void {
  window.chrome?.webview?.postMessageWithAdditionalObjects?.(message, additionalObjects)
}

export function isHostMessage(value: unknown): value is HostMessage {
  if (!value || typeof value !== 'object') {
    return false
  }

  let serialized: string
  try {
    serialized = JSON.stringify(value)
  } catch {
    return false
  }
  if (new TextEncoder().encode(serialized).byteLength > maximumMessageBytes) {
    return false
  }

  const message = value as Partial<HostMessage>
  if (message.type === 'restoreViewport' && !isRestoreViewportPayload(message.payload)) return false

  return message.protocolVersion === protocolVersion
    && (message.type === 'loadDocument'
      || message.type === 'setDocumentType'
      || message.type === 'requestSnapshot'
      || message.type === 'command'
      || message.type === 'applyStyles'
      || message.type === 'localizeFindBar'
      || message.type === 'unsafeEmphasisResponse'
    || message.type === 'restoreViewport'
      || message.type === 'markSaved'
      || message.type === 'refreshOutline'
      || message.type === 'codeFormatResult'
      || message.type === 'setCodeFormatterSettings')
    && typeof message.documentId === 'string'
    && message.documentId.length > 0
    && typeof message.revision === 'number'
    && Number.isSafeInteger(message.revision)
    && message.revision >= 0
    && (message.requestId === undefined || typeof message.requestId === 'string')
}

export function isRestoreViewportPayload(payload: unknown): payload is {
  scrollTop?: number
  selection?: { from: number; to: number }
  readingAnchor?: unknown
} {
  if (!payload || typeof payload !== 'object') return false
  const record = payload as Record<string, unknown>
  if ('scrollTop' in record && typeof record.scrollTop !== 'number') return false
  if ('selection' in record) {
    const selection = record.selection
    if (!selection || typeof selection !== 'object') return false
    const value = selection as Record<string, unknown>
    if (typeof value.from !== 'number' || typeof value.to !== 'number') return false
  }
  if ('readingAnchor' in record && !isReadingAnchorInput(record.readingAnchor)) return false
  return true
}
