import { Extension, type JSONContent } from '@tiptap/core'
import { Plugin } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import type { Node } from '@tiptap/pm/model'

/** A deliberately narrow shortcut for large, unambiguous prose. In particular
 * single newlines, links, list markers and indentation still go through Markdown. */
export function plainProseDocument(source: string): JSONContent | undefined {
  if (source.length < 65536 || /[^\p{L}\p{N} .,!?，。！？、；：\r\n-]/u.test(source)
    || (source.includes('-') && /(?:^|[^\p{L}\p{N}])-|-(?![\p{L}\p{N}])/u.test(source))
    || /www\.|(?:^|\n)(?: |\d{1,9}\.(?: |\r?\n|$))| (?:\r?\n|$)|\r(?!\n)/i.test(source)) return
  const lines = source.replace(/\r?\n$/, '').split(/\r?\n\r?\n/)
  if (lines.some(line => !line || line.includes('\n'))) return
  return { type: 'doc', content: lines.map(text => ({ type: 'paragraph', content: [{ type: 'text', text }] })) }
}

const longBlock = 256 * 1024
export const longTextThreshold = 32 * 1024
const segment = longTextThreshold
const cache = new WeakMap<Node, DecorationSet>()
function visualBreak() {
  const el = document.createElement('span')
  el.className = 'markleaf-visual-break'
  el.setAttribute('aria-hidden', 'true')
  return el
}

/** Split the browser's inline layout without adding characters or changing
 * ProseMirror positions, serialization, history or the source block. */
export function longBlockDecorations(doc: Node): DecorationSet {
  if (doc.content.size < longTextThreshold) return DecorationSet.empty
  const saved = cache.get(doc)
  if (saved) return saved
  const widgets: Decoration[] = []
  doc.descendants((node, pos) => {
    if (node.content.size < longTextThreshold) return false
    if (!node.isTextblock) return true
    if (node.type.name === 'paragraph' || node.type.name === 'heading') {
      widgets.push(Decoration.node(pos, pos + node.nodeSize, { class: 'markleaf-long-prose' }))
    }
    if (node.content.size < longBlock) return false
    let next = segment
    node.forEach((leaf, offset) => {
      if (!leaf.isText) return
      const text = leaf.text!
      while (next < offset + text.length - 1) {
        let at = Math.max(next - offset, 1)
        const lower = Math.max(0, at - 512)
        const space = text.slice(lower, at + 1).lastIndexOf(' ') + lower
        if (space >= lower) at = space + 1
        else {
          // Avoid splitting surrogate pairs, combining sequences and emoji.
          while (at < text.length && (/[\uDC00-\uDFFF\u200d]/.test(text[at]!) || text[at - 1] === '\u200d'
            || /[\p{M}\p{Emoji_Modifier}]/u.test(String.fromCodePoint(text.codePointAt(at)!)))) at++
        }
        if (at < text.length) widgets.push(Decoration.widget(pos + 1 + offset + at, visualBreak,
          { key: 'markleaf-visual-break', side: -1, ignoreSelection: true }))
        next = offset + at + segment
      }
    })
    return false
  })
  const set = DecorationSet.create(doc, widgets)
  cache.set(doc, set)
  return set
}

export const LongDocumentLayout = Extension.create({
  name: 'longDocumentLayout',
  addProseMirrorPlugins() {
    return [new Plugin({ props: { decorations: state => longBlockDecorations(state.doc) } })]
  },
})
