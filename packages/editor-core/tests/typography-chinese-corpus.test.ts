import { describe, expect, it } from 'vitest'
import { createLayoutWork } from '../../typography/src/layout-work'
import { createTypographyJob } from '../src/typography/typography-job'
import type { ProjectionSnapshot } from '../src/index'

// Chinese paragraphs from Chen Shuo's "Knuth-Plass line breaking explained"
// (github.com/chenshuo/typeset), set at his measure of 19 characters per line.
// The breaks are pinned so that a change to the spacing rules or the search
// shows its effect on real text here; the CJK-only paragraphs lay out with no
// stretch at all, the mixed one is where the word spaces take the slack.
const snapshot: ProjectionSnapshot = { id: 'p', revision: 0, environmentKey: 'env', text: '', width: 304,
  graphemeOffsets: [], language: 'zh', direction: 'ltr', alignment: 'default',
  runs: [{ from: 0, to: 0, styleKey: 's', css: { 'font-size': '16px' } }], nodeFrom: 0, nodeTo: 1, segmentFrom: 1, segmentTo: 2 }

/** CJK and full-width punctuation 16px, ASCII 8px, space 4px. */
function plan(text: string) {
  const snap: ProjectionSnapshot = { ...snapshot, text, graphemeOffsets: [...Array(text.length + 1).keys()], runs: [{ ...snapshot.runs[0]!, to: text.length }] }
  const work = createLayoutWork(() => 0)
  const job = createTypographyJob({ snapshot: snap, work,
    measurement: { dispose() {}, measureBatch(_s, lines) { return lines.map(l => ({ key: l.key, naturalWidth:
      l.key.startsWith('space:') ? 4 : [...text.slice(l.from, l.contentTo)].reduce((n, ch) => n + (ch === ' ' ? 4 : ch.charCodeAt(0) < 128 ? 8 : 16), 0) })) } } })
  const cp = { work, shouldYield: () => false, isCancelled: () => false }
  let result: ReturnType<typeof job.step> = job.step(cp)
  for (let i = 0; result.status === 'yielded' && i < 4000; i++) result = work.run(() => job.step(cp))
  job.dispose()
  if (result.status !== 'planned') return result
  return result.plan.lines.map(l => text.slice(l.from, l.contentTo))
}
const lines = ['天下之患，最不可为者，名为治平无事，而', '其实有不测之忧。坐观其变，而不为之所，', '则恐至於不可救；起而强为之，则天下狃於',
  '治平之安而不吾信。惟仁人君子豪杰之士，', '为能出身为天下犯大难，以求成大功；此固', '非勉强期月之间，而苟以求名之所能也。']

describe('Chinese corpus at nineteen characters per line', () => {
  it('laysOutChaoCuoLunInSixLinesWithoutLooseness', () => {
    // The paper needs looseness -1 to get six lines, and pays for it with two
    // lines squeezed to the limit; here every line but the last is exactly full.
    expect(plan('天下之患，最不可为者，名为治平无事，而其实有不测之忧。坐观其变，而不为之所，则恐至於不可救；起而强为之，则天下狃於治平之安而不吾信。惟仁人君子豪杰之士，为能出身为天下犯大难，以求成大功；此固非勉强期月之间，而苟以求名之所能也。')).toEqual(lines)
  })
  it('keepsOpeningQuotesAndBracketsOffTheEndOfALine', () => {
    expect(plan('《论语》子曰：“学而时习之，不亦说乎？有朋自远方来，不亦乐乎？人不知而不愠，不亦君子乎？”'))
      .toEqual(['《论语》子曰：“学而时习之，不亦说乎？', '有朋自远方来，不亦乐乎？人不知而不愠，', '不亦君子乎？”'])
    expect(plan('子曰：“参乎，吾道一以贯之。”曾子曰：“唯。”子出，门人问曰：“何谓也？”曾子曰：“夫子之道，忠恕而已矣。”'))
      .toEqual(['子曰：“参乎，吾道一以贯之。”曾子曰：', '“唯。”子出，门人问曰：“何谓也？”曾', '子曰：“夫子之道，忠恕而已矣。”'])
  })
  it('breaksBetweenHanCharactersAndInsideBracketsButNotInsideALatinWord', () => {
    expect(plan('有效的 HTML（HyperText Markup Language）文档')).toEqual(['有效的 HTML（HyperText Markup', 'Language）文档'])
  })
  it('letsWordSpacesTakeTheSlackInMixedText', () => {
    // Three of the four lines stretch, and the second one stretches its three
    // word spaces to almost three times their width while the CJK gaps take
    // only part of theirs. Pinned as the known behaviour of the spacing rules.
    expect(plan('Markdown 是一种轻量级标记语言，由 John Gruber 在 2004 年创建。它使用纯文本格式编写文档，然后转换成有效的 HTML（HyperText Markup Language）文档。'))
      .toEqual(['Markdown 是一种轻量级标记语言，由 John', 'Gruber 在 2004 年创建。它使用纯文本', '格式编写文档，然后转换成有效的 HTML', '（HyperText Markup Language）文档。'])
  })
})
