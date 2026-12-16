import imagePagination from "./image-pagination.js?raw"
import { parseDocument } from 'yaml'
import { normalizeCodeLanguage, renderHighlightedCode } from './code-highlight'
import codeHighlightCss from './code-highlight.css?raw'
import { applyTableLayoutDOM } from './table-layout-extension'
import { assignHeadingAnchors } from './outline'
import { getImageResourcePath } from './image-resources'
import { resolveMermaidTheme } from './typography'
// Document serialization and typography shared by native hosts and VS Code.
import { renderEscapedCaptionHtml } from './editor'
import { applyExportPagination, exportPaginationCss, type ExportPaginationOptions } from './export-pagination'
import { renderMermaidInHtml, type MermaidThemeName } from './mermaid'

/** Use the parsed document so code samples and nested quotations cannot supply a title. */
export function automaticExportTitle(html: string, fallback: string): string {
  const body = new DOMParser().parseFromString(html, 'text/html').body
  const yaml = body.querySelector(':scope > [data-markleaf-front-matter]')?.textContent
  if (yaml) {
    const doc = parseDocument(yaml, { logLevel: 'silent' })
    const title = doc.get('title')
    if (!doc.errors.length && typeof title === 'string' && title.trim()) return title.trim().replace(/[\r\n]+/g, ' ')
  }
  for (const heading of body.querySelectorAll('body > h1')) {
    for (const br of heading.querySelectorAll('br')) br.replaceWith(' ')
    const text = heading.textContent?.trim().replace(/[\r\n]+/g, ' ')
    if (text) return text
  }
  return fallback.trim()
}

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

function renderEditorHtmlForExport(
  html: string,
  preserveEmptyParagraphs = false,
  pagination: ExportPaginationOptions,
  visualCjkAutoSpacing = true,
  allowTableColumnResize = true,
): string {
  const parsed = new DOMParser().parseFromString(html, 'text/html')
  // editor.getHTML() serializes the language but omits node views and decorations.
  for (const code of parsed.body.querySelectorAll<HTMLElement>('pre > code')) {
    const pre = code.parentElement!
    const language = pre.dataset.language?.trim() || code.dataset.language?.trim()
      || Array.from(code.classList).find(name => name.startsWith('language-'))?.slice(9)
    if (!language) continue
    pre.dataset.language = language
    renderHighlightedCode(code, code.textContent ?? '', normalizeCodeLanguage(language))
  }
  applyTableLayoutDOM(parsed.body, true, allowTableColumnResize)
  assignHeadingAnchors(parsed.body)
  for (const image of parsed.body.querySelectorAll('img')) {
    const path = getImageResourcePath(image)
    if (path) image.setAttribute('src', path)
  }

  for (const frontMatter of Array.from(parsed.body.querySelectorAll('[data-markleaf-front-matter]'))) {
    frontMatter.remove()
  }

  for (const caption of Array.from(parsed.body.querySelectorAll<HTMLElement>('figcaption.markleaf-figcaption'))) {
    caption.innerHTML = renderEscapedCaptionHtml(escapeHtml(caption.textContent ?? ''))
  }

  for (const paragraph of Array.from(parsed.body.querySelectorAll<HTMLParagraphElement>('p'))) {
    if (preserveEmptyParagraphs && isEmptyExportParagraph(paragraph)) {
      paragraph.innerHTML = '&nbsp;'
      continue
    }

    const match = new RegExp(`^\\s*\\u2060?\\[\\^([^\\]\\n]+)\\]:[ \\t]*(.*)$`, 's').exec(paragraph.textContent ?? '')
    if (!match) continue

    const label = match[1]!.trim()
    const body = match[2] ?? ''
    const prefixLength = match[0].length - body.length
    paragraph.classList.add('markleaf-footnote-def')
    paragraph.classList.add('markleaf-footnote-def-export')
    paragraph.dataset.footnoteLabel = label
    removeTextPrefix(paragraph, prefixLength)
    const labelElement = parsed.createElement('span')
    labelElement.className = 'markleaf-footnote-def-label'
    labelElement.textContent = `[${label}] `
    paragraph.insertBefore(labelElement, paragraph.firstChild)
  }

  if (visualCjkAutoSpacing) {
    applyCjkAutoSpacingToExport(parsed)
  }

  return applyExportPagination(parsed.body.innerHTML, pagination)
}

function applyCjkAutoSpacingToExport(parsed: Document): void {
  const textNodes: Text[] = []
  const walker = parsed.createTreeWalker(parsed.body, NodeFilter.SHOW_TEXT)
  while (walker.nextNode()) {
    if (walker.currentNode instanceof Text) textNodes.push(walker.currentNode)
  }

  for (const textNode of textNodes) {
    const parent = textNode.parentElement
    if (!parent || parent.closest('pre, code, .katex, .markleaf-mermaid')) continue
    const text = textNode.data
    const boundaries: number[] = []
    for (let index = 1; index < text.length; index += 1) {
      const previous = text[index - 1]!
      const current = text[index]!
      if ((isCjkAutoSpacingCharacter(previous) && isWesternAutoSpacingCharacter(current))
        || (isWesternAutoSpacingCharacter(previous) && isCjkAutoSpacingCharacter(current))) {
        boundaries.push(index)
      }
    }
    if (boundaries.length === 0) continue

    const fragment = parsed.createDocumentFragment()
    let start = 0
    for (const boundary of boundaries) {
      fragment.append(parsed.createTextNode(text.slice(start, boundary)))
      const spacer = parsed.createElement('span')
      spacer.className = 'markleaf-cjk-autospace-widget'
      spacer.setAttribute('aria-hidden', 'true')
      fragment.append(spacer)
      start = boundary
    }
    fragment.append(parsed.createTextNode(text.slice(start)))
    textNode.replaceWith(fragment)
  }
}

function isCjkAutoSpacingCharacter(character: string): boolean {
  return /[\u2e80-\u9fff\uf900-\ufaff\u3040-\u30ff\uac00-\ud7af]/u.test(character)
}

function isWesternAutoSpacingCharacter(character: string): boolean {
  return /[A-Za-z0-9]/.test(character)
}

function isEmptyExportParagraph(paragraph: HTMLParagraphElement): boolean {
  if ((paragraph.textContent ?? '').replace(/\u00a0/g, '').trim().length > 0) {
    return false
  }
  return !Array.from(paragraph.childNodes).some((node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      return ((node.textContent ?? '').replace(/\u00a0/g, '').trim().length > 0)
    }
    if (!(node instanceof HTMLElement)) {
      return false
    }
    return node.tagName.toLowerCase() !== 'br'
  })
}

function removeTextPrefix(element: HTMLElement, length: number): void {
  let remaining = Math.max(0, length)
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT)
  const emptyTextNodes: Text[] = []

  while (remaining > 0) {
    const node = walker.nextNode()
    if (!(node instanceof Text)) break

    if (node.data.length <= remaining) {
      remaining -= node.data.length
      emptyTextNodes.push(node)
      continue
    }

    node.data = node.data.slice(remaining)
    remaining = 0
  }

  for (const node of emptyTextNodes) {
    node.remove()
  }
}

export type ExportHtmlInput = {
  signal?: AbortSignal
  rawBodyHtml: string
  resolved: { rootClass: string; css: string }
  format: string
  mermaidTheme?: MermaidThemeName
  strictRendering?: boolean
  header?: string
  footer?: string
  fontSize?: number
  lineHeight?: number
  maxWidth?: number
  allowTableColumnResize?: boolean
  visualCjkAutoSpacing?: boolean
  colorSchemeCss?: string
  baseCss: string
  title?: string
  webTitle?: string
  titleSourceHtml?: string
  language?: string
  /** Full-surface capture expands the viewport before taking the screenshot. */
  imageCaptureMode?: 'scroll' | 'fullSurface'
  fontFamily?: string
  keepTablesTogether?: boolean
  keepHeadingsWithNextBlock?: boolean
  editorLoc: Partial<Record<'alertNote' | 'alertTip' | 'alertImportant' | 'alertWarning' | 'alertCaution', string>>
}

export async function generateExportHtml({
  signal, rawBodyHtml, resolved, format, mermaidTheme, strictRendering = false, header = '', footer = '', fontSize = 16,
  lineHeight = 1.6, maxWidth = 820, visualCjkAutoSpacing = true, allowTableColumnResize = true,
  colorSchemeCss = '', baseCss, title = '', webTitle = '', titleSourceHtml = rawBodyHtml, language = 'zh-CN',
  imageCaptureMode = 'scroll', fontFamily,
  keepTablesTogether = false, keepHeadingsWithNextBlock = false, editorLoc,
}: ExportHtmlInput): Promise<string> {
  const [{ renderMathInHtml }, { katexCss }] = await Promise.all([import('./export-math'), import('./export-katex-css')])
  signal?.throwIfAborted()
  if (format === 'html' || format === 'pdf') {
    title = (format === 'html' && webTitle.trim()) || automaticExportTitle(titleSourceHtml, title)
      || (language.startsWith('zh') ? '未命名' : language.startsWith('ja') ? '名称未設定' : 'Untitled')
  }
  const isPdf = format === 'pdf'
  const isImage = format === 'image'
  const bodyHtml = await renderMermaidInHtml(renderEditorHtmlForExport(
    // strictRendering 时公式渲染失败必须抛出，导出端据此报错而不是产出半成品。
    renderMathInHtml(rawBodyHtml, strictRendering),
    isPdf,
    { keepTablesTogether, keepHeadingsWithNextBlock },
    visualCjkAutoSpacing,
    allowTableColumnResize,
  ), mermaidTheme ?? resolveMermaidTheme(resolved.css), strictRendering, signal)
  signal?.throwIfAborted()
  const rootClass = [
    resolved.rootClass,
    /@mode:\s*dark\b/i.test(colorSchemeCss) ? 'markleaf-theme-dark' : '',
    imageCaptureMode === 'fullSurface' ? 'markleaf-capture-full-surface' : '',
    isPdf ? 'markleaf-export-pdf' : '',
    isImage ? 'markleaf-export-image' : '',
  ].filter(Boolean).join(' ')

  return `<!DOCTYPE html>
<html lang="${escapeHtml(language)}">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>${escapeHtml(title || 'MarkLeaf')}</title>
<style>
* { box-sizing: border-box; }
${katexCss}
${baseCss}
.markleaf-document { text-autospace: ${visualCjkAutoSpacing ? 'normal' : 'no-autospace'}; }
.markleaf-document .markleaf-cjk-autospace-widget {
  display: inline-block;
  width: 0.35em;
  min-width: 0.35em;
  height: 1px;
  overflow: hidden;
  vertical-align: baseline;
  pointer-events: none;
}
${colorSchemeCss}
${resolved.css}
${codeHighlightCss}
.markleaf-document pre[data-language]::before {
  content: attr(data-language);
  display: block;
  text-align: right;
  color: var(--text-secondary, #626973);
  font: 0.85em/1.3 monospace;
  margin-bottom: 0.35em;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  break-after: avoid;
  user-select: none;
}
.markleaf-document pre { -webkit-print-color-adjust: exact; print-color-adjust: exact; }
${exportPaginationCss}
/* 导出文档的排版内边距（编辑器侧由 #editor 承担）。 */
.markleaf-document {
  padding: 44px 56px 96px;
}
:root {
  --ml-font-size: ${fontSize}px;
  --ml-line-height: ${lineHeight};
  --ml-max-width: ${maxWidth}px;
  --markleaf-alert-note-title: ${JSON.stringify(editorLoc.alertNote ?? '备注')};
  --markleaf-alert-tip-title: ${JSON.stringify(editorLoc.alertTip ?? '提示')};
  --markleaf-alert-important-title: ${JSON.stringify(editorLoc.alertImportant ?? '重要')};
  --markleaf-alert-warning-title: ${JSON.stringify(editorLoc.alertWarning ?? '警告')};
  --markleaf-alert-caution-title: ${JSON.stringify(editorLoc.alertCaution ?? '注意')};
}
html { font-size: var(--ml-font-size); -webkit-print-color-adjust: exact; print-color-adjust: exact; }
.markleaf-document table { max-width: 100%; }
.markleaf-export-image pre, .markleaf-export-image pre code { white-space: pre-wrap; overflow-wrap: anywhere; }
body { margin: 0; background: var(--bg-primary); }
.markleaf-export-image,
.markleaf-export-image .markleaf-document {
  width: calc(var(--ml-max-width) + 112px);
  max-width: none;
  margin-left: 0;
  margin-right: 0;
}
.markleaf-export-image #export-root {
  width: calc(var(--ml-max-width) + 112px);
  max-width: none;
  margin-left: 0;
  margin-right: 0;
}
.markleaf-export-image {
  /* 截图端按 scrollHeight 决定整页高度（WKWebView 与 VS Code 均如此），
     因此默认保留文档滚动范围；隐藏 overflow 会把长图塌缩成一屏。 */
  overflow-x: hidden !important;
  overflow-y: auto !important;
}
.markleaf-export-image.markleaf-capture-full-surface {
  /* WebView2 expands the viewport and captures one full surface before
     slicing. Do not create a scroll container there: Chromium may reuse its
     first viewport texture for the expanded area, producing repeated rows. */
  overflow: hidden !important;
}
/* Keep scrollbars out of the captured surface. */
.markleaf-export-image,
.markleaf-export-image html,
.markleaf-export-image body,
.markleaf-export-image * {
  scrollbar-width: none !important;
  -ms-overflow-style: none !important;
}
.markleaf-export-image::-webkit-scrollbar,
.markleaf-export-image html::-webkit-scrollbar,
.markleaf-export-image body::-webkit-scrollbar,
.markleaf-export-image *::-webkit-scrollbar {
  width: 0 !important;
  height: 0 !important;
  display: none !important;
}
.markleaf-export-image html,
html:has(body.markleaf-export-image) {
  scrollbar-width: none !important;
  -ms-overflow-style: none !important;
}
html:has(body.markleaf-export-image)::-webkit-scrollbar {
  width: 0 !important;
  height: 0 !important;
  display: none !important;
}
/* ---- PDF export: let print-dialog margins control spacing ---- */
.markleaf-export-pdf .markleaf-document {
  padding: 0 5px;
  max-width: none;
  width: 100%;
  margin-left: 0;
  margin-right: 0;
}
.markleaf-export-pdf.markleaf-style-print .markleaf-document {
  padding-left: 5px;
  padding-right: 5px;
  max-width: none;
  width: 100%;
  margin-left: 0;
  margin-right: 0;
}
.markleaf-export-pdf .export-header,
.markleaf-export-pdf .export-footer {
  padding-left: 5px;
  padding-right: 5px;
  width: 100%;
}
/* Android WebView's print adapter repeats fixed elements on every page. Keep
   them out of normal flow so the document body keeps the same pagination in
   preview and in the saved PDF. Chromium exposes the paged-media counters for
   these generated spans. */
.markleaf-export-pdf .export-header,
.markleaf-export-pdf .export-footer {
  position: fixed;
  left: 0;
  right: 0;
  z-index: 2;
  margin: 0;
  background: var(--bg-primary);
  font-size: 0.82em;
}
.markleaf-export-pdf .export-header { top: 0; }
.markleaf-export-pdf .export-footer { bottom: 0; }
.markleaf-export-pdf .export-header .markleaf-page-number::after,
.markleaf-export-pdf .export-footer .markleaf-page-number::after {
  content: counter(page);
}
.markleaf-export-pdf .export-header .markleaf-page-total::after,
.markleaf-export-pdf .export-footer .markleaf-page-total::after {
  content: counter(pages);
}
.markleaf-export-pdf .markleaf-document {
  padding-top: 24px;
  padding-bottom: 24px;
}

/* PDF export: prevent horizontal overflow (scrollbars) and wrap long lines. */
.markleaf-export-pdf .markleaf-document pre {
  white-space: pre-wrap;
  word-wrap: break-word;
  overflow-wrap: break-word;
  word-break: break-all;
  overflow-x: hidden;
  box-decoration-break: clone;
}
.markleaf-export-pdf .markleaf-document pre code {
  white-space: pre-wrap;
  word-wrap: break-word;
  overflow-wrap: break-word;
  word-break: break-all;
}
.markleaf-export-pdf .markleaf-document blockquote {
  box-decoration-break: clone;
  -webkit-box-decoration-break: clone;
}
.markleaf-export-pdf .markleaf-document .markleaf-alert {
  box-decoration-break: clone;
  -webkit-box-decoration-break: clone;
  overflow: visible;
}
.markleaf-export-pdf .markleaf-document table {
  width: auto;
  max-width: 100%;
  table-layout: auto;
  word-wrap: break-word;
  overflow-wrap: break-word;
}
.markleaf-export-pdf .markleaf-document .markleaf-mermaid,
.markleaf-export-pdf .markleaf-document .markleaf-mermaid-view,
.markleaf-export-pdf .markleaf-document .markleaf-mermaid-export {
  display: flex;
  justify-content: center;
}

.export-header, .export-footer {
  width: min(100%, var(--ml-max-width));
  margin: 0 auto;
  padding: 8px 56px;
}
.export-header { border-bottom: 1px solid #d8dee4; }
.export-footer { border-top: 1px solid #d8dee4; margin-top: 24px; }
</style>
</head>
<body${rootClass ? ` class="${rootClass}"` : ''}>
<div id="export-root">
${header ? `<div class="export-header">${header}</div>` : ''}
<div class="markleaf-document"${fontFamily ? ` style="font-family: ${escapeHtml(fontFamily)}"` : ''}>${bodyHtml}</div>
${footer ? `<div class="export-footer">${footer}</div>` : ''}
</div>
<script>
${isImage ? imagePagination : ""}
;(function () {
  function fitMath() {
    var doc = document.querySelector('.markleaf-document');
    if (!doc) return;
    var items = doc.querySelectorAll('.katex-display');
    for (var i = 0; i < items.length; i++) {
      var el = items[i];
      el.style.fontSize = '';
      var available = el.clientWidth;
      if (available <= 0) continue;
      // 让容器收缩包裹到内容宽度后再量，避免居中溢出与内联片段导致的测量失真。
      var display = el.style.display;
      var width = el.style.width;
      el.style.display = 'inline-block';
      el.style.width = 'max-content';
      var content = el.getBoundingClientRect().width;
      el.style.display = display;
      el.style.width = width;
      if (content <= available) continue;
      var base = parseFloat(getComputedStyle(el).fontSize) || 16;
      el.style.fontSize = (base * available / content).toFixed(2) + 'px';
    }
  }
  window.__markleafFitMath = fitMath;
  // 等待 KaTeX 字体加载完成后再测量，避免用回退字体度量导致公式被误缩放。
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(fitMath);
  } else {
    fitMath();
  }
})();
</script>
</body>
</html>`
}
