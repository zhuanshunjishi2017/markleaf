import type { DocumentSnapshot, SourceChanges, WebviewMessage } from './vscode-protocol'

import { preserveDocumentLineEndings } from '@markleaf/editor-core'
import { documentReplacement } from './vscode-text-edit'

function applyChanges(markdown: string, message: SourceChanges): string | undefined {
  for (const changes of message.batches) {
    // VS Code offsets in each group refer to the same pre-change text.
    const pieces: string[] = []
    let cursor = 0
    for (let index = changes.length - 1; index >= 0; index--) {
      const { start, end, text } = changes[index]!
      if (!Number.isInteger(start) || !Number.isInteger(end) || start < cursor || end < start || end > markdown.length) {
        return undefined
      }
      pieces.push(markdown.slice(cursor, start), text)
      cursor = end
    }
    pieces.push(markdown.slice(cursor))
    markdown = pieces.join('')
  }
  return markdown
}

// Before the first paint no local transaction is possible. Fold contiguous
// snapshots and patches, leaving commands and version gaps in queue order.
export function initialSnapshot(base: DocumentSnapshot, next: SourceChanges | DocumentSnapshot): DocumentSnapshot | undefined {
  if (next.version < base.version) return base
  if (next.type === 'document') return next
  if (next.baseVersion !== base.version) return
  const markdown = applyChanges(base.markdown, next)
  if (markdown === undefined) return
  return { type: 'document', version: next.version, writable: next.writable, encoding: next.encoding, eol: next.eol, markdown }
}

/** One edit in flight, with the latest local snapshot queued behind it.
 * Acknowledgements never parse or replace the visible editor document. */
export class TextDocumentSync {
  private version = -1
  private sequence = 0
  private acknowledged = ''
  private visible = ''
  private source = ''
  private eol = '\n'
  private inFlight?: { sequence: number; markdown: string; source: string }
  private composing = false
  private deferredDocument?: DocumentSnapshot
  private flushRequests = new Set<number>()
  conflict: string | undefined

  constructor(private readonly callbacks: {
    post(message: WebviewMessage): void
    // Return the initial serialization to distinguish parsing from user edits.
    render(document: DocumentSnapshot): string
    status(): void
  }) {}

  get pending(): boolean {
    return this.inFlight !== undefined || this.visible !== this.acknowledged || this.composing
  }

  get markdown(): string { return this.visible }

  permissionChanged(writable: boolean): void {
    if (this.deferredDocument) this.deferredDocument.writable = writable
  }

  receiveChanges(message: SourceChanges): void {
    const base = this.deferredDocument
    if (message.version <= (base?.version ?? this.version)) return
    if (message.baseVersion !== (base?.version ?? this.version)) {
      this.callbacks.post({ type: 'requestDocument' })
      return
    }
    const markdown = applyChanges(base?.markdown ?? this.source, message)
    if (markdown === undefined) {
      this.callbacks.post({ type: 'requestDocument' })
      return
    }
    this.receiveDocument({ ...message, type: 'document', markdown })
  }

  receiveDocument(document: DocumentSnapshot): void {
    if (document.version < (this.deferredDocument?.version ?? this.version)) return
    // A repeated, already acknowledged host snapshot is not a concurrent edit.
    if ((this.pending || this.conflict) && document.version === this.version && document.markdown === this.source) return
    if (this.composing) {
      this.deferredDocument = document
      return
    }
    if (this.pending || this.conflict) {
      this.conflict = '文件已在其他视图中修改。未同步的编辑保留在此处，请先将它打开为草稿，再合并到源码。'
      this.callbacks.status()
      this.completeFlushes()
      return
    }
    this.reset(document)
  }

  reset(document: DocumentSnapshot): void {
    // Do not associate the old view with a new host version if parsing fails.
    const rendered = this.callbacks.render(document)
    this.inFlight = undefined
    this.deferredDocument = undefined
    this.conflict = undefined
    this.source = document.markdown
    this.eol = document.eol ?? (document.markdown.includes('\r\n') ? '\r\n' : '\n')
    this.version = document.version
    this.visible = this.acknowledged = rendered
    this.callbacks.status()
    this.completeFlushes()
  }

  change(markdown: string): void {
    this.visible = markdown
    this.sendNext()
  }

  setComposing(composing: boolean): void {
    this.composing = composing
    if (!composing && this.deferredDocument) {
      const document = this.deferredDocument
      this.deferredDocument = undefined
      this.receiveDocument(document)
    }
    this.sendNext()
  }

  accept(sequence: number, version: number): void {
    if (this.inFlight?.sequence !== sequence) return
    this.version = Math.max(this.version, version)
    this.source = this.inFlight.source
    this.acknowledged = this.inFlight.markdown
    this.inFlight = undefined
    this.sendNext()
  }

  reject(sequence: number, error: string): void {
    if (this.inFlight?.sequence !== sequence) return
    this.inFlight = undefined
    this.conflict = error
    this.callbacks.status()
    this.completeFlushes()
  }

  flush(requestId: number): void {
    this.flushRequests.add(requestId)
    this.sendNext()
  }

  private sendNext(): void {
    if (this.version >= 0 && !this.composing && !this.conflict && !this.inFlight
      && this.visible !== this.acknowledged) {
      const source = preserveDocumentLineEndings(this.visible, this.source, this.eol)
      const change = documentReplacement(this.source, source)
      if (change) {
        const sequence = ++this.sequence
        this.inFlight = { sequence, markdown: this.visible, source }
        this.callbacks.post({ type: 'edit', sequence, baseVersion: this.version, change })
      } else {
        this.acknowledged = this.visible
      }
    }
    this.callbacks.status()
    this.completeFlushes()
  }

  private completeFlushes(): void {
    if (this.pending && !this.conflict) return
    for (const requestId of this.flushRequests) {
      this.callbacks.post({ type: 'flushed', requestId, success: !this.conflict })
    }
    this.flushRequests.clear()
  }
}
