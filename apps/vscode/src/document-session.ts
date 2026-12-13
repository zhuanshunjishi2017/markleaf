import * as vscode from 'vscode'
import type { TextChange } from '../webview/src/vscode-text-edit'

type Client = {
  changed(event: vscode.TextDocumentChangeEvent, own: boolean): void
  saving(): Promise<boolean>
  permission(writable: boolean): void
}

function matches(document: vscode.TextDocument, patterns: Record<string, boolean>): boolean {
  return Object.entries(patterns).some(([pattern, enabled]) => {
    if (!enabled) return false
    const folder = vscode.workspace.getWorkspaceFolder(document.uri)
    const selector = folder && !pattern.startsWith('/') ? new vscode.RelativePattern(folder, pattern) : pattern
    return vscode.languages.match({ pattern: selector }, document) > 0
  })
}

export function configuredReadOnly(document: vscode.TextDocument): boolean {
  if (document.isUntitled) return false
  const files = vscode.workspace.getConfiguration('files', document.uri)
  return matches(document, files.get('readonlyInclude', {})) && !matches(document, files.get('readonlyExclude', {}))
}

/** One listener set, one write in flight and one save participant per TextDocument.
 * Each client still owns its own composition, dirty snapshot and selection. */
export class DocumentSession implements vscode.Disposable {
  private readonly clients = new Set<Client>()
  private readonly subscriptions: vscode.Disposable[]
  private applying?: { client: Client; change: TextChange; version?: number }
  private permissionRevision = 0
  private writable = false
  private disposed = false

  constructor(private readonly document: vscode.TextDocument, private readonly empty: () => void) {
    this.subscriptions = [
      vscode.workspace.onDidChangeTextDocument(event => {
        if (event.document !== document) return
        const edit = this.applying, first = event.contentChanges[0]
        const own = edit && edit.version === undefined && event.contentChanges.length === 1 && first
          && first.rangeOffset === edit.change.start && first.rangeLength === edit.change.end - edit.change.start
          && first.text === edit.change.text ? edit : undefined
        if (own) own.version = document.version
        for (const client of this.clients) client.changed(event, own?.client === client)
      }),
      vscode.workspace.onWillSaveTextDocument(event => {
        if (event.document !== document) return
        const pending = [...this.clients].map(client => client.saving())
        event.waitUntil(Promise.all(pending).then(() => undefined))
      }),
      vscode.workspace.onDidChangeConfiguration(event => {
        if (event.affectsConfiguration('files', document.uri)) void this.refreshPermissions()
      }),
    ]
  }

  get canWrite(): boolean { return this.writable && !this.disposed && !this.document.isClosed }

  async refreshPermissions(): Promise<void> {
    const revision = ++this.permissionRevision
    const doc = this.document
    let writable = vscode.workspace.fs.isWritableFileSystem(doc.uri.scheme) !== false && !configuredReadOnly(doc)
    if (writable && !doc.isUntitled && vscode.workspace.fs.stat) {
      try {
        const stat = await vscode.workspace.fs.stat(doc.uri)
        if (stat.permissions != null && (stat.permissions & vscode.FilePermission.Readonly) !== 0) writable = false
      } catch {
        // A new or transient document has no reliable stat yet. VS Code still
        // owns the buffer. Do not turn an I/O error into a successful save.
      }
    }
    if (revision !== this.permissionRevision || this.disposed) return
    if (this.writable !== writable) {
      this.writable = writable
      for (const client of this.clients) client.permission(writable)
    }
  }

  attach(client: Client): vscode.Disposable {
    this.clients.add(client)
    return { dispose: () => {
      this.clients.delete(client)
      if (!this.clients.size) this.dispose()
    } }
  }

  async apply(client: Client, version: number, change: TextChange): Promise<number> {
    const doc = this.document
    if (!this.canWrite || configuredReadOnly(doc)) throw new Error('文件只读，编辑已保留为草稿。')
    if (this.applying || version !== doc.version || !this.clients.has(client)) throw new Error('文件版本已改变，请合并冲突草稿。')
    const start = doc.positionAt(change.start), end = doc.positionAt(change.end)
    if (doc.offsetAt(start) !== change.start || doc.offsetAt(end) !== change.end) throw new Error('无效的文本范围。')
    const batch = new vscode.WorkspaceEdit()
    batch.replace(doc.uri, new vscode.Range(start, end), change.text)
    const edit = this.applying = { client, change, version: undefined as number | undefined }
    try {
      const applied = await vscode.workspace.applyEdit(batch)
      if (!applied || edit.version !== doc.version) throw new Error('VS Code 未能确认此次编辑，请检查冲突草稿。')
      return doc.version
    } finally { this.applying = undefined }
  }

  dispose(): void {
    if (this.disposed) return
    this.disposed = true
    for (const item of this.subscriptions) item.dispose()
    this.clients.clear()
    this.empty()
  }
}
