// Embedded only in image exports. All coordinates are integer output pixels.
// Each tuple is [source offset, source height, extra top, extra bottom].
// The original document already has outer padding on its first and last page.
window.__markleafImagePages = function (height, scale, limit) {
  if (!Number.isSafeInteger(height) || height < 1 || !Number.isSafeInteger(limit) ||
      limit < 1 || !Number.isFinite(scale) || scale <= 0) throw Error('Invalid image dimensions')
  if (height <= limit) return [[0, height, 0, 0]]
  const pad = Math.min(Math.round(32 * scale), Math.floor((limit - 1) / 3))
  const capacity = limit - 2 * pad
  const root = document.getElementById('export-root')
  const rect = el => {
    const r = el.getBoundingClientRect()
    return [Math.floor(r.top * scale), Math.ceil(r.bottom * scale)]
  }
  const blocks = []
  const lines = []
  const headings = []
  const heading = /^H[1-6]$/
  const items = root.querySelectorAll('.markleaf-document > *, li, tr, pre, figure, img, svg, .katex-display, .export-header, .export-footer')
  for (const el of items) {
    const [top, bottom] = rect(el)
    if (bottom <= top) continue
    if (bottom - top <= capacity && !el.matches('ul,ol')) blocks.push([top, bottom])
    if (heading.test(el.tagName) && el.nextElementSibling) {
      const [start, end] = rect(el.nextElementSibling)
      headings.push([top, end - top <= capacity ? end : Math.min(end, start + Math.ceil(32 * scale))])
    }
    if (el.matches('img,svg,.katex-display,tr') && bottom - top <= capacity) lines.push([top, bottom])
  }
  // Measure rendered lines, including soft wraps, rather than counting newlines.
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  const range = document.createRange()
  while (walker.nextNode()) {
    const node = walker.currentNode
    if (!node.data.trim() || node.parentElement.closest('svg,.katex,script,style')) continue
    range.selectNodeContents(node)
    for (const r of range.getClientRects()) {
      if (r.height > 0 && r.width > 0) lines.push([Math.floor(r.top * scale), Math.ceil(r.bottom * scale)])
    }
  }
  // Union overlapping intervals once. Binary search avoids rescanning long
  // documents for every page. Touching intervals still permit a cut.
  function boundaries(intervals) {
    const merged = []
    for (const [a, b] of intervals.sort((x, y) => x[0] - y[0])) {
      const last = merged[merged.length - 1]
      if (last && a < last[1]) last[1] = Math.max(last[1], b)
      else merged.push([a, b])
    }
    return end => {
      let lo = 0, hi = merged.length
      while (lo < hi) {
        const mid = (lo + hi) >>> 1
        if (merged[mid][0] < end) lo = mid + 1
        else hi = mid
      }
      const previous = merged[lo - 1]
      return previous && previous[1] > end ? previous[0] : end
    }
  }
  // Do not leave the document's bottom padding alone on a final page.
  const lastLine = lines.reduce((last, line) => line[1] > last[1] ? line : last, [0, 0])
  const blockCut = boundaries([...blocks, ...headings, ...lines])
  const lineCut = boundaries(lines)
  const pages = []
  let y = 0
  while (y < height) {
    const top = y ? pad : 0
    if (height - y <= limit - top) {
      pages.push([y, height - y, top, 0])
      break
    }
    let end = y + limit - top - pad
    if (lastLine[0] > y && lastLine[1] <= end && height - lastLine[0] <= limit - pad) {
      end = lastLine[0]
    }
    let cut = blockCut(end)
    if (cut <= y) cut = lineCut(end)
    // An indivisible object taller than the page must still make progress.
    if (cut <= y) cut = end
    pages.push([y, cut - y, top, pad])
    y = cut
  }
  return pages
}
