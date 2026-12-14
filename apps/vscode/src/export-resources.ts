import * as vscode from 'vscode'
import { extname } from 'node:path'
import { resolveDocumentLink } from './resources'
import type { ExportHtmlResult } from '../webview/src/vscode-export-options'
import { exportStrings } from '../webview/src/vscode-export-strings'
import { readImageBytes, maximumImageBytes } from './image-bytes'

const maximumEmbeddedBytes = 64 * 1024 * 1024
const mimeTypes: Record<string, string> = { '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.gif': 'image/gif', '.svg': 'image/svg+xml', '.webp': 'image/webp', '.bmp': 'image/bmp', '.avif': 'image/avif' }

export async function embedExportImages(document: vscode.TextDocument, result: ExportHtmlResult, signal: AbortSignal, language: string): Promise<string> {
  const s = exportStrings(language)
  const urls: string[] = []
  const marker = /(?<=\s)src="markleaf-export-image:(\d+)"/g
  const occurrences = new Map<number, number>()
  for (const match of result.html.matchAll(marker)) {
    const index = Number(match[1])
    occurrences.set(index, (occurrences.get(index) ?? 0) + 1)
  }
  let size = 0
  signal.throwIfAborted()
  const stop = new AbortController()
  const work = AbortSignal.any([signal, stop.signal])
  const entries = result.images.entries()
  async function embed(index: number, source: string) {
    signal.throwIfAborted()
    try {
      let dataUri: string
      if (/^data:image\/(png|jpeg|gif|webp|svg\+xml|bmp|avif);base64,[A-Za-z0-9+/]*={0,2}$/.test(source)) {
        if (source.length > 64 + Math.ceil(maximumImageBytes / 3) * 4 || Buffer.byteLength(source.slice(source.indexOf(',') + 1), 'base64') > maximumImageBytes) throw new Error(s.largeImage)
        dataUri = source
      } else {
        const uri = resolveDocumentLink(document, source)
        if (!uri || uri.scheme === 'mailto') throw new Error(s.unsupportedImage)
        let mime = mimeTypes[extname(uri.path).toLowerCase()]
        const { bytes, contentType } = await readImageBytes(uri, s.largeImage, work)
        if (contentType && Object.values(mimeTypes).includes(contentType)) mime = contentType
        if (!mime) throw new Error(s.unsupportedImage)
        if (!bytes.byteLength) throw new Error(s.missingImage)
        dataUri = `data:${mime};base64,${Buffer.from(bytes).toString('base64')}`
      }
      size += dataUri.length * (occurrences.get(index) ?? 1)
      if (size > maximumEmbeddedBytes) throw new Error(s.totalImages)
      urls[index] = dataUri
    } catch (error) {
      signal.throwIfAborted()
      throw new Error(`${s.missingImage}: ${source.startsWith('data:') ? 'data:image' : source}\n${error instanceof Error ? error.message : String(error)}`)
    }
  }
  async function worker() {
    for (const [index, source] of entries) {
      work.throwIfAborted()
      await embed(index, source)
    }
  }
  try {
    await Promise.all(Array.from({ length: Math.min(4, result.images.length) }, worker))
    signal.throwIfAborted()
    return result.html.replace(marker, (_, index) => {
      if (!urls[index]) throw new Error(s.missingImage)
      return 'src="' + urls[index] + '"'
    })
  } finally { stop.abort() }
}
