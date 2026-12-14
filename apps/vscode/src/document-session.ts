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
  private permissionCheck?: Promise<void>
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
      vscode.window.onDidChangeWindowState(event => {
        if (event.focused) void this.refreshPermissions()
      }),
      vscode.workspace.onDidChangeConfiguration(event => {
        if (event.affectsConfiguration('files', document.uri)) void this.refreshPermissions()
      }),
    ]
  }

  get canWrite(): boolean { return this.writable && !this.disposed && !this.document.isClosed }

  refreshPermissions(): Promise<void> {
    const check: Promise<void> = this.checkWritable().then(writable => {
      if (this.disposed) return
      // A write waiting for a superseded check must wait for its successor.
      if (this.permissionCheck !== check) return this.permissionCheck
      if (this.writable !== writable) {
        this.writable = writable
        for (const client of this.clients) client.permission(writable)
      }
    })
    this.permissionCheck = check
    return check
  }

  private async checkWritable(): Promise<boolean> {
    const doc = this.document
    let writable = vscode.workspace.fs.isWritableFileSystem(doc.uri.scheme) !== false && !configuredReadOnly(doc)
    if (writable && !doc.isUntitled && vscode.workspace.fs.stat) {
      try {
        const stat = await vscode.workspace.fs.stat(doc.uri)
        if (stat.permissions != null && (stat.permissions & vscode.FilePermission.Readonly) !== 0) writable = false
      } catch (error) {
        // Only a new file can legitimately lack metadata. A failed permission
        // check must not silently grant write access.
        writable = (error as { code?: string } | null)?.code === 'FileNotFound'
      }
    }
    return writable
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
    // File permissions may change without a configuration or text event.
    await this.refreshPermissions()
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
