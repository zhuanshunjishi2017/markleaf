import * as vscode from 'vscode'

export const maximumImageBytes = 16 * 1024 * 1024

/** Bound both the declared length and the actual response. A provider can
 * change the file between stat and read, and HTTP can omit Content-Length. */
export async function readImageBytes(uri: vscode.Uri, tooLarge: string, signal?: AbortSignal) {
  signal?.throwIfAborted()
  if (uri.scheme !== 'http' && uri.scheme !== 'https') {
    const stat = await vscode.workspace.fs.stat(uri)
    if (stat.size > maximumImageBytes) throw new Error(tooLarge)
    signal?.throwIfAborted()
    const bytes = await vscode.workspace.fs.readFile(uri)
    if (bytes.byteLength > maximumImageBytes) throw new Error(tooLarge)
    signal?.throwIfAborted()
    return { bytes, contentType: undefined }
  }
  const timeout = AbortSignal.timeout(30_000)
  const response = await fetch(uri.toString(), { signal: signal ? AbortSignal.any([signal, timeout]) : timeout })
  const reader = response.body?.getReader()
  try {
    if (!response.ok || !reader) throw new Error('HTTP ' + response.status + ' ' + response.statusText)
    if (Number(response.headers.get('content-length')) > maximumImageBytes) throw new Error(tooLarge)
    const chunks: Uint8Array[] = []
    let length = 0
    for (;;) {
      const chunk = await reader.read()
      if (chunk.done) break
      length += chunk.value.byteLength
      if (length > maximumImageBytes) throw new Error(tooLarge)
      chunks.push(chunk.value)
    }
    return { bytes: Buffer.concat(chunks), contentType: response.headers.get('content-type')?.split(';')[0]?.trim() }
  } finally {
    await reader?.cancel()
    reader?.releaseLock()
  }
}
