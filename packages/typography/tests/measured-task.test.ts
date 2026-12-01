import { describe, expect, it } from 'vitest'
import { createMeasuredPlanningTask } from '../src/measured-task'
import { createLayoutWork } from '../src/layout-work'
import { candidateGapSlots } from '../src/spacing'
import type { ParagraphSnapshot } from '../src/layout-model'
const snapshot: ParagraphSnapshot = { id: 'p', revision: 1, environmentKey: 'env', text: '中文中文', width: 32,
  graphemeOffsets: [0, 1, 2, 3, 4], language: 'zh', direction: 'ltr', alignment: 'default',
  runs: [{ from: 0, to: 4, styleKey: 's', css: { 'font-size': '16px' } }] }
function solve(slice: number) {
  const work = createLayoutWork(() => 0)
  const task = createMeasuredPlanningTask({ snapshot, slots: [], measurements: new Map(), excludedEdges: new Set(), mode: 'natural' })
  let yields = 0
  for (let guard = 0; guard < 1000; guard++) {
    let checks = 0
    const result = task.step({ work, shouldYield: () => ++checks > slice, isCancelled: () => false })
    if (result.status === 'yielded') { yields++; continue }
    if (result.status === 'needs-measurement') {
      task.supplyMeasurements(result.requests.map(r => ({ key: r.key, naturalWidth: (r.contentTo - r.from) * 16 })))
      continue
    }
    return { result, yields, checks: work.stats().edgeChecks }
  }
  throw Error('task never terminated')
}
describe('resumable measured planning', () => {
  it.each([1, 1000])('continuesMeasuredReachabilityWithoutSpeculativePruning slice=%s', slice => {
    const text = '中'.repeat(21), work = createLayoutWork(() => 0)
    const task = createMeasuredPlanningTask({ snapshot: { ...snapshot, text, width: 100,
      graphemeOffsets: Array.from({ length: 22 }, (_, i) => i), runs: [{ ...snapshot.runs[0]!, to: 21 }] },
      slots: [], measurements: new Map(), excludedEdges: new Set(['0:11:11']), mode: 'justified', measurementStrategy: 'reachable' })
    const queried = new Set<string>()
    for (let guard = 0; guard < 10_000; guard++) {
      let calls = 0
      const result = task.step({ work, shouldYield: () => ++calls > slice, isCancelled: () => false })
      if (result.status === 'yielded') continue
      if (result.status === 'needs-measurement') {
        expect(result.requests.length).toBeLessThanOrEqual(4)
        for (const r of result.requests) {
          expect(r.key).not.toBe('0:11:11')
          expect(queried.has(r.key)).toBe(false)
          queried.add(r.key)
        }
        task.supplyMeasurements(result.requests.map(r => ({ key: r.key, naturalWidth: (r.contentTo - r.from) * 10 })))
        continue
      }
      expect(result).toMatchObject({ status: 'planned', plan: { lines: [{ from: 0, to: 10 }, { from: 10, to: 20 }, { from: 20, to: 21 }] } })
      task.dispose()
      return
    }
    throw Error('reachable acquisition did not terminate')
  })
  it('backtracksFromAMeasuredDeadEndAndCancelsWhileAwaitingWidths', () => {
    const task = createMeasuredPlanningTask({ snapshot, slots: [], mode: 'justified', measurementStrategy: 'reachable',
      measurements: new Map([['0:1:1', { key: '0:1:1', naturalWidth: 32 }]]), excludedEdges: new Set() })
    const cp = { work: createLayoutWork(() => 0), shouldYield: () => false, isCancelled: () => false }
    let done = false
    for (let i = 0; i < 200; i++) {
      const result = task.step(cp)
      if (result.status === 'yielded') continue
      if (result.status === 'needs-measurement') {
        expect(task.step({ ...cp, isCancelled: () => true })).toEqual({ status: 'cancelled' })
        task.supplyMeasurements(result.requests.map(r => ({ key: r.key,
          naturalWidth: r.key === '0:2:2' ? 32 : r.key === '2:4:4' ? 16 : 64 })))
        continue
      }
      expect(result).toMatchObject({ status: 'planned', plan: { lines: [{ from: 0, to: 2 }, { from: 2, to: 4 }] } })
      done = true; break
    }
    expect(done).toBe(true)
    task.dispose()
    expect(task.step(cp)).toEqual({ status: 'cancelled' })
  })
  it('keepsNaturalLineSpacingDuringReachableAcquisition', () => {
    const task = createMeasuredPlanningTask({ snapshot, slots: candidateGapSlots(snapshot, new Map()), mode: 'natural',
      measurementStrategy: 'reachable', measurements: new Map(), excludedEdges: new Set() })
    const cp = { work: createLayoutWork(() => 0), shouldYield: () => false, isCancelled: () => false }
    for (let i = 0; i < 500; i++) {
      const result = task.step(cp)
      if (result.status === 'yielded') continue
      if (result.status === 'needs-measurement') {
        task.supplyMeasurements(result.requests.map(r => ({ key: r.key, naturalWidth: (r.contentTo - r.from) * 15 })))
        continue
      }
      expect(result).toMatchObject({ status: 'planned', plan: { lines: [{ from: 0, to: 2, naturalWidth: 30 }, { from: 2, to: 4, naturalWidth: 30 }] } })
      if (result.status === 'planned') expect(result.plan.lines.flatMap(l => l.gaps).every(g => g.adjustment === 0)).toBe(true)
      task.dispose(); return
    }
    throw Error('natural acquisition did not terminate')
  })
  it('discardsSuspendedAcquisitionWhenCorrectionFinalizesAMeasuredGraph', () => {
    const task = createMeasuredPlanningTask({ snapshot, slots: [], mode: 'justified', measurementStrategy: 'reachable',
      measurements: new Map(), excludedEdges: new Set() })
    const cp = { work: createLayoutWork(() => 0), shouldYield: () => false, isCancelled: () => false }
    let result = task.step(cp)
    while (result.status === 'yielded') result = task.step(cp)
    expect(result.status).toBe('needs-measurement')
    task.supplyMeasurements([{ key: '0:1:1', naturalWidth: 32 }, { key: '1:4:4', naturalWidth: 16 }], true)
    do { result = task.step(cp) } while (result.status === 'yielded')
    expect(result).toMatchObject({ status: 'planned', plan: { lines: [{ from: 0, to: 1 }, { from: 1, to: 4 }] } })
    task.dispose()
  })
  it('chargesNeighborCandidateChecksToTheSameEdgeBudget', () => {
    const work = createLayoutWork(() => 0)
    const task = createMeasuredPlanningTask({ snapshot, slots: [], measurements: new Map(), excludedEdges: new Set(), mode: 'natural' })
    const cp = { work, shouldYield: () => false, isCancelled: () => false }
    let result = task.step(cp)
    while (result.status === 'yielded') result = task.step(cp)
    expect(result.status).toBe('needs-measurement')
    // Four boundaries: 1+2+3+4 DP pairs, then 2*3 + 3*2 neighbor pairs.
    // Invalid/eagerly-rejected pairs still consumed an edge check.
    expect(work.stats().edgeChecks).toBe(22)
  })
  it('canFinalizeTheBestFullyMeasuredPathWhenAnUnmeasuredEstimateRanksHigher', () => {
    const task = createMeasuredPlanningTask({ snapshot, slots: [], excludedEdges: new Set(), mode: 'natural',
      measurements: new Map([['0:1:1', 16], ['1:4:4', 32], ['2:4:4', 32], ['0:3:3', 48], ['0:4:4', 64]].map(([key, naturalWidth]) => [key as string, { key: key as string, naturalWidth: naturalWidth as number }])) })
    const cp = { work: createLayoutWork(() => 0), shouldYield: () => false, isCancelled: () => false }
    let result = task.step(cp)
    while (result.status === 'yielded') result = task.step(cp)
    expect(result.status).toBe('needs-measurement')
    task.supplyMeasurements([], true)
    do { result = task.step(cp) } while (result.status === 'yielded')
    expect(result).toMatchObject({ status: 'planned', plan: { lines: [{ from: 0, to: 1 }, { from: 1, to: 4 }] } })
  })
  it('resumesInsidePreparationAndEdgeSearchWithoutRevisitingEdges', () => {
    const tiny = solve(1), large = solve(1000)
    expect(tiny.yields).toBeGreaterThan(10)
    expect(tiny.checks).toBe(large.checks)
    expect(tiny.result).toEqual(large.result)
    expect(tiny.result).toMatchObject({ status: 'planned', plan: { lines: [{ from: 0, to: 2 }, { from: 2, to: 4 }] } })
  })
  it.each([1, 7, 100])('sliceSizeDoesNotChangePlan %s', size => {
    expect(solve(size).result).toEqual(solve(1000).result)
  })
  it('rescoresAfterNewWidthsInsteadOfKeepingAnEstimatedPath', () => {
    const task = createMeasuredPlanningTask({ snapshot: { ...snapshot, text: 'iiii', width: 20 }, slots: [], measurements: new Map(), excludedEdges: new Set(), mode: 'justified' })
    const checkpoint = { work: createLayoutWork(() => 0), shouldYield: () => false, isCancelled: () => false }
    let first = task.step(checkpoint)
    while (first.status === 'yielded') first = task.step(checkpoint)
    expect(first).toMatchObject({ status: 'needs-measurement', requests: [{ key: '0:4:4' }] })
    task.supplyMeasurements([{ key: '0:4:4', naturalWidth: 14 }])
    let result = task.step(checkpoint)
    while (result.status === 'yielded') result = task.step(checkpoint)
    expect(result).toMatchObject({ status: 'planned', plan: { lines: [{ naturalWidth: 14 }] } })
  })
  it('cancelsAndDisposesWithoutReturningAnOldPlan', () => {
    const task = createMeasuredPlanningTask({ snapshot, slots: [], measurements: new Map(), excludedEdges: new Set(), mode: 'natural' })
    const checkpoint = { work: createLayoutWork(() => 0), shouldYield: () => false, isCancelled: () => true }
    expect(task.step(checkpoint)).toEqual({ status: 'cancelled' })
    task.dispose()
    expect(task.step({ ...checkpoint, isCancelled: () => false })).toEqual({ status: 'cancelled' })
  })
})

/** English text at 10px per letter and 4px per space; `wide` measures 160px, wider than the 104px measure. */
function solveEnglish(text: string, wide: string) {
  const snap: ParagraphSnapshot = { ...snapshot, text, width: 104, language: 'en',
    graphemeOffsets: [...Array(text.length + 1).keys()], runs: [{ from: 0, to: text.length, styleKey: 's', css: { 'font-size': '16px' } }] }
  const slots = candidateGapSlots(snap, new Map([...text.matchAll(/ /g)].map(m => [m.index, 4])))
  const task = createMeasuredPlanningTask({ snapshot: snap, slots, measurements: new Map(), excludedEdges: new Set(), mode: 'justified', measurementStrategy: 'reachable' })
  const work = createLayoutWork(() => 0)
  for (let guard = 0; guard < 2000; guard++) {
    const result = task.step({ work, shouldYield: () => false, isCancelled: () => false })
    if (result.status === 'yielded') continue
    if (result.status === 'needs-measurement') {
      task.supplyMeasurements(result.requests.map(r => ({ key: r.key, naturalWidth:
        text.slice(r.from, r.contentTo).split(' ').reduce((n, w) => n + (w === wide ? 160 : w.length * 10), 0) * 1
        + (text.slice(r.from, r.contentTo).match(/ /g)?.length ?? 0) * 4 })))
      continue
    }
    task.dispose()
    return result
  }
  throw Error('task never terminated')
}

describe('a token wider than the measure', () => {
  const url = 'https://example.com/a/very/long/path/that/keeps/going/forever/and/ever'
  it('takesALineOfItsOwnAndLetsTheRestOfTheParagraphJustify', () => {
    const text = `alpha beta supercalifragilistic gamma delta`
    const result = solveEnglish(text, 'supercalifragilistic')
    expect(result.status).toBe('planned')
    if (result.status !== 'planned') throw Error('an over-wide word must not fail the paragraph')
    expect(result.plan.lines.map(l => [text.slice(l.from, l.contentTo), l.breakReason, l.naturalWidth]))
      .toEqual([['alpha beta', 'optimal', 94], ['supercalifragilistic', 'forced', 160], ['gamma delta', 'paragraph-end', 104]])
    // The forced line keeps its natural spacing: nothing is squeezed to make it fit.
    expect(result.plan.lines[1]!.gaps.every(g => g.adjustment === 0)).toBe(true)
  })
  it('alsoTakesALineWhenItIsFirstOrLast', () => {
    for (const [text, expected] of [
      ['supercalifragilistic alpha beta gamma delta', [['supercalifragilistic', 'forced'], ['alpha beta', 'optimal'], ['gamma delta', 'paragraph-end']]],
      ['alpha beta gamma delta supercalifragilistic', [['alpha beta', 'optimal'], ['gamma delta', 'optimal'], ['supercalifragilistic', 'paragraph-end']]],
    ] as const) {
      const result = solveEnglish(text, 'supercalifragilistic')
      expect(result.status).toBe('planned')
      if (result.status !== 'planned') throw Error('an over-wide word must not fail the paragraph')
      expect(result.plan.lines.map(l => [text.slice(l.from, l.contentTo), l.breakReason])).toEqual(expected)
    }
  })
  it('letsTheShortWordBeforeItStayShortInsteadOfFailing', () => {
    // "alpha" alone is 54px short of the measure and has no gap to stretch. The
    // token after it cannot be added to its line either, so the line stays short
    // on purpose instead of failing the paragraph.
    const text = `alpha ${url} gamma`
    const result = solveEnglish(text, url)
    expect(result.status).toBe('planned')
    if (result.status !== 'planned') throw Error('a short word before an over-wide token must not fail the paragraph')
    expect(result.plan.lines.map(l => [text.slice(l.from, l.contentTo).slice(0, 12), l.breakReason, l.naturalWidth]))
      .toEqual([['alpha', 'spacing-limit', 50], [url.slice(0, 12), 'forced', 160], ['gamma', 'paragraph-end', 50]])
    expect(result.plan.lines[0]!.gaps.every(g => g.adjustment === 0)).toBe(true)
  })
  it('keepsAShortLineShortOnlyWhenTheNextTokenCannotBeAddedToIt', () => {
    // "alpha beta" fits on one line: nothing stays short, nothing is forced.
    const result = solveEnglish('alpha beta', '«none»')
    expect(result.status).toBe('planned')
    if (result.status !== 'planned') throw Error('an ordinary two-word paragraph must still plan')
    expect(result.plan.lines.map(l => [l.from, l.contentTo, l.breakReason])).toEqual([[0, 10, 'paragraph-end']])
  })
  it('neverChoosesAForcedLineWhileAFeasibleOneExists', () => {
    // No over-wide token here: the ordinary two-lines solution must be unchanged.
    const result = solveEnglish('alpha beta gamma delta', '«none»')
    expect(result.status).toBe('planned')
    if (result.status !== 'planned') throw Error('an ordinary paragraph must still plan')
    expect(result.plan.lines.map(l => [l.from, l.contentTo, l.breakReason])).toEqual([[0, 10, 'optimal'], [11, 22, 'paragraph-end']])
    expect(result.plan.lines[0]!.gaps.map(g => g.adjustment)).toEqual([10])
  })
})
