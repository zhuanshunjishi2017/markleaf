import { describe, expect, it } from 'vitest'
import { createLayoutWork } from '../../typography/src/layout-work'
import { createTypographyJob } from '../src/typography/typography-job'
import type { ProjectionSnapshot } from '../src/index'

// A paragraph whose longest token nearly fills the measure, driven through the real
// job: the estimated first round, the switch to reachable acquisition, and the
// forced pass have to hand over to each other for this to plan at all.
const snapshot: ProjectionSnapshot = { id: 'p', revision: 0, environmentKey: 'env', text: '', width: 648,
  graphemeOffsets: [], language: 'zh', direction: 'ltr', alignment: 'default',
  runs: [{ from: 0, to: 0, styleKey: 's', css: { 'font-size': '16px' } }], nodeFrom: 0, nodeTo: 1, segmentFrom: 1, segmentTo: 2 }
const url = 'https://example.com/a/very/long/path/that/keeps/going/forever/and/ever/endless'

/** CJK 16px, ASCII 8px, space 4px. */
function plan(text: string, width: number) {
  const snap: ProjectionSnapshot = { ...snapshot, text, width,
    graphemeOffsets: [...Array(text.length + 1).keys()], runs: [{ ...snapshot.runs[0]!, to: text.length }] }
  const work = createLayoutWork(() => 0)
  const job = createTypographyJob({ snapshot: snap, work,
    measurement: { dispose() {}, measureBatch(_s, lines) { return lines.map(l => ({ key: l.key, naturalWidth:
      l.key.startsWith('space:') ? 4 : [...text.slice(l.from, l.contentTo)].reduce((n, ch) => n + (ch === ' ' ? 4 : ch.charCodeAt(0) < 128 ? 8 : 16), 0) })) } } })
  const cp = { work, shouldYield: () => false, isCancelled: () => false }
  let result: ReturnType<typeof job.step> = job.step(cp)
  for (let i = 0; result.status === 'yielded' && i < 4000; i++) result = work.run(() => job.step(cp))
  job.dispose()
  return result
}
const shape = (result: ReturnType<typeof plan>, text: string) =>
  result.status === 'planned' ? result.plan.lines.map(l => [text.slice(l.from, l.contentTo), l.breakReason]) : result

describe('a token the line before it cannot reach', () => {
  it('plansWhenTheTokenNearlyFillsTheMeasure', () => {
    const text = `先说结论，然后看这个链接 ${url} 再继续写几个字，把这一段撑得足够长，长到需要换行才行。`
    // 78 ASCII characters make 624 of 648: the token fits by itself, and has room for
    // the character after it, but not beside the 192px before it, and that lead-in has
    // no gap to stretch across the measure.
    expect(shape(plan(text, 648), text)).toEqual([
      ['先说结论，然后看这个链接', 'spacing-limit'], [`${url} 再`, 'optimal'], ['继续写几个字，把这一段撑得足够长，长到需要换行才行。', 'paragraph-end']])
  })
  it('plansWhenTheTokenIsWiderThanTheMeasure', () => {
    const long = `${url}/and/more/segments/to/make/it/truly/over-wide`
    const text = `先说结论，然后看这个链接 ${long} 再继续写几个字。`
    expect(shape(plan(text, 648), text)).toEqual([
      ['先说结论，然后看这个链接', 'spacing-limit'], [long, 'forced'], ['再继续写几个字。', 'paragraph-end']])
  })
  it('plansLatinTextWithAShortWordBeforeTheToken', () => {
    const text = `alpha ${url} gamma`
    expect(shape(plan(text, 104), text)).toEqual([['alpha', 'spacing-limit'], [url, 'forced'], ['gamma', 'paragraph-end']])
  })
  it('stillFallsBackWhenNoTokenBlocksTheLine', () => {
    // Nothing here is over-wide or blocking: an ordinary paragraph must plan normally.
    const text = '先说结论，然后看这个链接，再继续写几个字。'
    const result = plan(text, 96)
    expect(result.status).toBe('planned')
    if (result.status !== 'planned') throw Error('an ordinary paragraph must plan')
    expect(result.plan.lines.every(l => ['optimal', 'spacing-limit', 'paragraph-end'].includes(l.breakReason))).toBe(true)
  })
})
