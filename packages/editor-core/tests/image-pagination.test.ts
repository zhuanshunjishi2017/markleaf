import { describe, expect, it } from 'vitest'
import { generateExportHtml } from '../src/export-html'

type Plan = (height: number, scale: number, limit: number) => [number, number, number, number][]

async function planner(blocks: [string, number, number][] = [], lines: [number, number][] = []) {
  const html = await generateExportHtml({ format: 'image', rawBodyHtml: '<p>text</p>',
    resolved: { rootClass: '', css: '' }, baseCss: '', editorLoc: {} })
  const doc = new DOMParser().parseFromString(html, 'text/html')
  const parent = doc.querySelector('.markleaf-document')!
  for (const [tag, top, bottom] of blocks) {
    const el = doc.createElement(tag)
    el.getBoundingClientRect = () => new DOMRect(0, top, 100, bottom - top)
    parent.append(el)
  }
  const range = doc.createRange()
  range.getClientRects = () => lines.map(([a,b]) => new DOMRect(0, a, 10, b - a)) as unknown as DOMRectList
  doc.createRange = () => range
  // Evaluate the actual inline script, including its boundary with formula fitting.
  const host: { __markleafImagePages?: Plan } = {}
  new Function('window', 'document', doc.querySelector('script')!.textContent!)(host, doc)
  return host.__markleafImagePages!
}

describe('image pagination', () => {
  it('covers every pixel once and respects the cap for fractional and integer scales', async () => {
    const plan = await planner()
    for (const scale of [1, 1.5, 2, 3, 4]) {
      for (const limit of [1, 1000, 12000, 30000]) {
        for (const height of [1, limit, limit + 1, limit * 3 + 7]) {
          let cursor = 0
          const pages = plan(height, scale, limit)
          if (height <= limit) expect(pages).toEqual([[0, height, 0, 0]])
          for (const [y, size, top, bottom] of pages) {
            expect(y).toBe(cursor)
            expect(size).toBeGreaterThan(0)
            expect(size + top + bottom).toBeLessThanOrEqual(limit)
            cursor += size
          }
          expect(cursor).toBe(height)
        }
      }
    }
    for (const n of [-1, 0, NaN, Infinity]) {
      expect(() => plan(n, 1, 1000)).toThrow()
      expect(() => plan(1000, n, 1000)).toThrow()
      expect(() => plan(1000, 1, n)).toThrow()
    }
  })

  it.each(['pre','table','p','img','li','figure','svg'])('moves a complete %s with its heading', async tag => {
    const plan = await planner([['h2', 400, 425], [tag, 435, 720]])
    expect(plan(800, 2, 1000)).toEqual([[0, 800, 0, 0]])
    expect(plan(1600, 2, 1000)).toEqual([[0, 800, 0, 64], [800, 800, 64, 0]])
  })

  it('uses row and wrapped line boundaries inside oversized blocks', async () => {
    const table = await planner([['table', 10, 1700], ['tr', 900, 1010]])
    expect(table(1800, 1, 1000)[0]).toEqual([0, 900, 0, 32])
    const code = await planner([['pre', 10, 2000]], [[958.5, 979], [958, 972], [1890, 1908]])
    expect(code(2100, 1, 1000)).toEqual([[0,958,0,32],[958,932,32,32],[1890,210,32,0]])
  })

  it('keeps text on the last page and advances past an oversized object', async () => {
    const plan = await planner([['img', 0, 2500]], [[900, 920]])
    expect(plan(1001, 1, 1000)[1]).toEqual([900, 101, 32, 0])
    expect(plan(2600, 1, 1000)[0]![1]).toBe(968)
  })
})
