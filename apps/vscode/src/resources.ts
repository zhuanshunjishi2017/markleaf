import * as vscode from 'vscode'

export function documentDirectory(document: vscode.TextDocument): vscode.Uri | undefined {
  if (document.isUntitled) return vscode.workspace.workspaceFolders?.[0]?.uri
  return vscode.Uri.joinPath(document.uri, '..')
}

/** Resolve against the document URI, so remote documents retain their authority. */
export function resolveDocumentLink(document: vscode.TextDocument, value: string): vscode.Uri | undefined {
  const href = value.trim()
  if (!href) return undefined
  if (/^https?:\/\//i.test(href) || /^mailto:/i.test(href)) return vscode.Uri.parse(href)
  if (/^file:/i.test(href)) return vscode.Uri.parse(href)
  if (/^[a-z]:[\\/]/i.test(href)) return vscode.Uri.file(href)
  if (/^[a-z][a-z\d+.-]*:/i.test(href) || href.startsWith('//')) return undefined
  const base = documentDirectory(document)
  if (!base) return undefined
  const match = /^([^?#]*)(?:\?([^#]*))?(?:#(.*))?$/.exec(href)
  if (!match) return undefined
  let pathPart = match[1] ?? ''
  try { pathPart = decodeURIComponent(pathPart) } catch { /* Literal invalid percent escapes. */ }
  pathPart = pathPart.replace(/\\/g, '/')
  const uri = pathPart.startsWith('/') ? base.with({ path: pathPart }) : vscode.Uri.joinPath(base, pathPart)
  return uri.with({ query: match[2] ?? '', fragment: match[3] ?? '' })
}

export function localResourceRoots(document: vscode.TextDocument, assets: vscode.Uri): vscode.Uri[] {
  const directory = documentDirectory(document)
  const roots = [assets, ...(vscode.workspace.workspaceFolders ?? []).map(folder => folder.uri), ...(directory ? [directory] : [])]
  // Changing Webview.options after mount recreates the frame. Preflight
  // ordinary Markdown image references before the first editable paint.
  const source = document.getText()
  for (const match of source.matchAll(/!\[[^\]\r\n]*\]\(\s*(?:<([^>\r\n]+)>|([^\s)]+))/g)) {
    const value = match[1] ?? match[2]!
    if (!/^(?:file:|[a-z]:[\\/]|[\\/])|(?:^|[\\/])\.\.(?:[\\/]|$)/i.test(value)) continue
    const uri = resolveDocumentLink(document, value)
    if (uri && uri.scheme !== 'http' && uri.scheme !== 'https' && uri.scheme !== 'mailto') roots.push(vscode.Uri.joinPath(uri, '..'))
  }
  return extendRoots([], roots)
}

export function extendRoots(roots: readonly vscode.Uri[], candidates: vscode.Uri[]): vscode.Uri[] {
  const next = [...roots]
  for (const uri of candidates) {
    if (!next.some(parent => parent.scheme === uri.scheme && parent.authority === uri.authority &&
      (parent.path === uri.path || uri.path.startsWith(parent.path.replace(/\/$/, '') + '/')))) next.push(uri)
  }
  return next
}
