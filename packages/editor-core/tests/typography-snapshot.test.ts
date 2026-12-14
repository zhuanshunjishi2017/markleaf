import { afterEach, describe, expect, it } from 'vitest'
import { createEditor } from '../src/index'
import { extractProjectionSnapshots, typographyRunStyle } from '../src/typography/projection-snapshot'

const cleanups: Array<() => void> = []
afterEach(() => { cleanups.splice(0).forEach(f => f()); document.body.innerHTML = '' })
function setup(text: string) {
  const mount = document.createElement('div'); document.body.append(mount)
  const editor = createEditor(mount, text, false)
  cleanups.push(() => editor.destroy())
  editor.view.dom.querySelectorAll('p').forEach((p, i) => {
    p.style.fontSize = '16px'; p.style.fontFamily = 'serif'; p.style.textAlign = ''
    p.getBoundingClientRect = () => ({ width: i ? 600 : 320 } as DOMRect)
  })
  return editor
}
describe('typography snapshot', () => {
  it('preserves first-line indentation without projecting a full-width line past the paragraph', () => {
    const editor = setup('印刷样式中文 English\n\nregular')
    const paragraph = editor.view.dom.querySelector('p')!
    paragraph.style.textIndent = '2em'
    const [indented, regular] = extractProjectionSnapshots(editor.view, 0, 0)
    expect(indented).toMatchObject({ eligible: false, reason: 'author-alignment' })
    expect(regular?.eligible).toBe(true)
    paragraph.style.textIndent = '0px'
    expect(extractProjectionSnapshots(editor.view, 0, 0)[0]?.eligible).toBe(true)
  })

  it('keeps huge text blocks on native layout without disabling adjacent short paragraphs', () => {
    const editor = setup('数据x '.repeat(8200) + 'End\n\nregular')
    const [huge, regular] = extractProjectionSnapshots(editor.view, 0, 0)
    expect(huge).toMatchObject({ eligible: false, reason: 'budget-exceeded' })
    expect(regular?.eligible).toBe(true)
  })

  it('includesTheAutomaticCjkSpacingPreferenceInTheMeasuredEnvironment', () => {
    const editor = setup('中文English中文'), root = document.documentElement
    const previous = root.classList.contains('markleaf-cjk-autospace')
    cleanups.push(() => root.classList.toggle('markleaf-cjk-autospace', previous))
    root.classList.remove('markleaf-cjk-autospace')
    const off = extractProjectionSnapshots(editor.view, 0, 0)[0]!
    root.classList.add('markleaf-cjk-autospace')
    const on = extractProjectionSnapshots(editor.view, 0, 0)[0]!
    if (!off.eligible || !on.eligible) throw Error('missing snapshot')
    expect(off.snapshot).toMatchObject({ cjkAutoSpacing: false })
    expect(on.snapshot).toMatchObject({ cjkAutoSpacing: true })
    expect(on.snapshot.environmentKey).not.toBe(off.snapshot.environmentKey)
  })
  it('extractsActualParagraphWidthAndRuns', () => {
    const editor = setup('中文 **English**\n\n第二段')
    const snapshots = extractProjectionSnapshots(editor.view, 7, 2)
    expect(snapshots.every(x => x.eligible)).toBe(true)
    if (!snapshots[0]!.eligible || !snapshots[1]!.eligible) throw Error('missing snapshot')
    expect(snapshots.map(x => x.eligible && x.snapshot.width)).toEqual([320, 600])
    const s = snapshots[0]!.snapshot
    expect(s.alignment).toBe('default'); expect(s.revision).toBe(7)
    expect(s.runs).toHaveLength(2)
    expect(s.runs[0]!.styleKey).not.toBe(s.runs[1]!.styleKey)
    expect(Object.isFrozen(s)).toBe(true)
    expect(extractProjectionSnapshots(editor.view, 7, 3)[0]).not.toEqual(snapshots[0])
  })
  it('preservesAuthorAlignmentAndRejectsUnsupportedText', () => {
    const editor = setup('中文\n\nA\tB\n\n- 列表')
    editor.view.dom.querySelector('p')!.style.textAlign = 'left'
    const all = extractProjectionSnapshots(editor.view, 1, 0)
    expect(all[0]).toMatchObject({ eligible: false, reason: 'author-alignment' })
    expect(all[1]).toMatchObject({ eligible: false, reason: 'unsupported-text' })
    expect(all[2]?.eligible).toBe(true)
    if (!all[2]?.eligible) throw Error('missing list snapshot')
    expect(all[2].snapshot.width).toBeGreaterThan(0)
  })
  it('keepsHardBreakSegmentsWithinOneParent', () => {
    const editor = setup('A👍  \n中文')
    const all = extractProjectionSnapshots(editor.view, 1, 0)
    expect(all).toHaveLength(2)
    if (!all[0]!.eligible || !all[1]!.eligible) throw Error('ineligible')
    expect(all[0]!.snapshot.nodeFrom).toBe(all[1]!.snapshot.nodeFrom)
    expect(all[0]!.snapshot.graphemeOffsets).toEqual([0, 1, 3])
    expect(all[1]!.snapshot.segmentFrom).toBe(5)
  })
  it('keepsLiteralLineFeedsInMarkdownTextAsSegmentBoundaries', () => {
    const editor = setup('中文English\nEnglish中文')
    expect(editor.state.doc.firstChild!.firstChild!.text).toBe('中文English\nEnglish中文')
    const before = editor.getJSON()
    const all = extractProjectionSnapshots(editor.view, 1, 0)
    expect(all.map(e => e.eligible && [e.snapshot.text, e.snapshot.segmentFrom, e.snapshot.segmentTo]))
      .toEqual([['中文English', 1, 10], ['English中文', 11, 20]])
    expect(editor.getJSON()).toEqual(before)
  })
  it('retainsStylesAndExactOffsetsAcrossTextAndHardBreakBoundaries', () => {
    const editor = setup('initial')
    editor.commands.setContent({ type: 'doc', content: [{ type: 'paragraph', content: [
      { type: 'text', text: '\n中\n\n文', marks: [{ type: 'bold' }] },
      { type: 'hardBreak' }, { type: 'text', text: 'English\n' },
    ] }] })
    const before = editor.getJSON()
    const all = extractProjectionSnapshots(editor.view, 1, 0)
    expect(all.map(e => e.eligible && [e.snapshot.text, e.snapshot.segmentFrom, e.snapshot.segmentTo]))
      .toEqual([['', 1, 1], ['中', 2, 3], ['', 4, 4], ['文', 5, 6], ['English', 7, 14], ['', 15, 15]])
    const textSegments = all.flatMap(e => e.eligible && e.snapshot.text ? [e.snapshot] : [])
    expect(textSegments.map(s => s.runs.map(r => [r.from, r.to]))).toEqual([[[0, 1]], [[0, 1]], [[0, 7]]])
    expect(textSegments[0]!.runs[0]!.styleKey).toBe(textSegments[1]!.runs[0]!.styleKey)
    expect(textSegments[0]!.runs[0]!.styleKey).not.toBe(textSegments[2]!.runs[0]!.styleKey)
    expect(editor.getJSON()).toEqual(before)
  })
  it('readsThroughTheProjectionsOwnSpansSoAResnapDoesNotLookLikeAStyleChange', () => {
    // The projection wraps text in spans of its own: a consumed space gets a zero
    // font size, a justified piece gets a padding. Those say how the engine draws
    // the text, not what style the text has. A snapshot taken again with them in
    // place must equal the one taken before, or the coordinator would treat its
    // own projection as a style change and relayout forever.
    const editor = setup('先说结论 https://example.com/a 再继续')
    const before = extractProjectionSnapshots(editor.view, 0, 0)[0]!
    if (!before.eligible) throw Error('missing snapshot')
    const paragraph = editor.view.dom.querySelector('p')!
    // Shape the DOM the way projectedPlanDecorations does: a line piece, a consumed
    // space and the next line as separate inline spans with inline styles.
    paragraph.innerHTML = '<span data-markleaf-typography-line-id="p:0:10:9" style="padding-inline-start: 0px">先说结论 https://example.com/a</span>'
      + '<span class="markleaf-typography-consumed" style="font-size: 0px"> </span>'
      + '<span data-markleaf-typography-line-id="p:11:16:16" data-markleaf-typography-line-alignment="natural">再继续</span>'
    const consumed = paragraph.querySelector('.markleaf-typography-consumed') as HTMLElement
    consumed.style.fontSize = '0px'
    const piece = paragraph.querySelector('[data-markleaf-typography-line-id]') as HTMLElement
    piece.style.paddingInlineStart = '0.4px'
    const after = extractProjectionSnapshots(editor.view, 0, 0)[0]!
    if (!after.eligible) throw Error('missing snapshot')
    expect(JSON.stringify(after.snapshot.runs)).toBe(JSON.stringify(before.snapshot.runs))
    expect(after.snapshot.environmentKey).toBe(before.snapshot.environmentKey)
  })
  it('readsAConsumedSpaceWithTheStyleOfItsContainer', () => {
    const container = document.createElement('p'); container.style.fontSize = '16px'; container.style.fontFamily = 'serif'
    const consumed = document.createElement('span'); consumed.className = 'markleaf-typography-consumed'; consumed.style.fontSize = '0px'
    container.append(consumed); document.body.append(container)
    expect(typographyRunStyle(consumed)['font-size']).toBe('16px')
    // A piece of a justified line carries its own padding, not its own font.
    const piece = document.createElement('span'); piece.setAttribute('data-markleaf-typography-line-id', 'x'); piece.style.paddingInlineStart = '2px'
    container.append(piece)
    expect(typographyRunStyle(piece)['font-size']).toBe('16px')
    expect(typographyRunStyle(piece)['font-family']).toBe('serif')
  })
})
