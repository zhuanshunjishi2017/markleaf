import { FOOTNOTE_DEFINITION_SENTINEL, protectFootnoteDefinitionsForVisualMarkdown, frontMatterTokenizer, highlightTokenizer, alertTokenizer, footnoteTokenizer, normalizeDisplayMathAfterList } from './document/markdown-syntax'
import { resolveImageResource, getImageResourcePath as getMarkLeafImagePath } from './image-resources'
import { resolveOutlineHeading, scrollToOutlineHeading } from './outline'
import { resolveEditorActions, getEditorSemanticContext, type EditorActionContext } from './command-state'
import { isHostCommandAllowed } from './host-command-policy'
import { exportMermaidImage, type MermaidImageFormat, type MermaidImageExport } from './mermaid-image-export'
import { documentStatistics, rangeStatistics } from './document-statistics'
import type { EditorCommandState, EditorStatus } from './editor-state'
export type { EditorCommandState, EditorStatus } from './editor-state'
import { Editor, Extension, InputRule, Mark, Node, ResizableNodeView, renderNestedMarkdownContent, getMarkRange, flattenExtensions, generateJSON, type JSONContent } from '@tiptap/core'
import { AllSelection, NodeSelection, Selection, TextSelection } from '@tiptap/pm/state'
import { Plugin, PluginKey, type Transaction, type EditorState } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { closeHistory } from '@tiptap/pm/history'
import { DOMSerializer, type Mark as ProseMirrorMark, type Node as ProseMirrorNode, type NodeType } from '@tiptap/pm/model'
import { CellSelection, TableMap, tableEditingKey, selectedRect } from '@tiptap/pm/tables'
import Image from '@tiptap/extension-image'
import Link from '@tiptap/extension-link'
import { Table, TableHeader, TableCell, renderTableToMarkdown } from '@tiptap/extension-table'
import TaskItem from '@tiptap/extension-task-item'
import { Markdown } from '@tiptap/markdown'
import StarterKit from '@tiptap/starter-kit'
import Bold from '@tiptap/extension-bold'
import Code from '@tiptap/extension-code'
import Italic from '@tiptap/extension-italic'
import { MarkdownUnderline } from './markdown-underline'
import { ContinuousInlineInput, continuousInlineMarkNames } from './inline-format-input'
import { serializeWithLiteralMarkers } from './markdown-literal-markers'
import CodeBlock from '@tiptap/extension-code-block'
import { getListMarker, ListItem } from '@tiptap/extension-list'
import { OrderedListMarkdown, TaskListMarkdown } from './markdown-block-tokenizers'
import { markdown as codeMirrorMarkdown } from '@codemirror/lang-markdown'
import { syntaxTree } from '@codemirror/language'
import { EditorState as CodeMirrorEditorState } from '@codemirror/state'
import { parseDocument } from 'yaml'
import { MathBlock, MathInline, mathNumberFromLatex } from './math'
import {
  formatCode,
  isFormatterSupportedLanguage,
  normalizeInlineCodeWhitespace,
  supportsExternalFormatterSelectionLineRanges,
  type CodeFormatSelectionRange,
} from './code-formatter'
import { Mermaid, rerenderMermaidElement, rerenderMermaidElements, setMermaidMarkdownCodeFence } from './mermaid'
import { preloadMathRenderer, renderMathToString } from './katex-runtime'
import { sharedEditorStrings, type SharedEditorStrings } from './shared-editor-strings'
import { clearDomSelection } from './native-selection'
import { TypographyProjection, typographyProjectionKey, typographyPlannedParagraphRanges, typographyFallbackParagraphRanges } from './typography/projection'

import { parseTableLayout, TABLE_LAYOUT_ATTRIBUTE } from './table-layout'
import { LayoutTableRow, TableLayoutInteraction, tableShape, tableLayoutAttributes, layoutTableTokenizer, parseLayoutTable, tableLayoutMarkdownPrefix, createTableLayoutView, tableLayoutCommand, setTableLayoutEnabled, isTableLayoutEnabled, selectedTable, isResizableTable, applyTableLayoutDOM } from './table-layout-extension'

const imageMetadataPrefix = 'markleaf:'
const imageMetadataSeparator = ' || '
const imageMetadataPattern = /(?:^| \|\| )markleaf:width=(\d+);height=(\d+);rotation=(0|90|180|270)(?:;caption=([^;]*))?$/
const imagePercentPattern = /(?:^| \|\| )markleaf:widthPct=(\d+);ratio=([\d.]+);rotation=(0|90|180|270)(?:;caption=([^;]*))?$/
const imageCaptionOnlyPattern = /(?:^| \|\| )markleaf:caption=([^;]*)$/

type ImageMetadata = {
  title: string | null
  width: number | null
  height: number | null
  widthPercent: number | null
  aspectRatio: number | null
  rotation: 0 | 90 | 180 | 270
  caption: string | null
}

const findHighlightKey = new PluginKey<FindHighlightState>('markleaf-find-highlight')
const editorFocusModeKey = new PluginKey<boolean>('markleaf-editor-focus-mode')
type FormatPreviewState = { command: string; from: number; to: number } | null
const formatPreviewKey = new PluginKey<FormatPreviewState>('markleaf-format-preview')
type TextMatch = { from: number; to: number }
type FindHighlightState = { matches: TextMatch[]; current: number }
type FootnoteDefinition = { label: string; body: string }
const EMPTY_PARAGRAPH_MARKDOWN = '&nbsp;'
const NBSP_CHAR = '\u00A0'
const VISUAL_INDENT = '  '
const MERMAID_CODE_BLOCK_LANGUAGE = 'mermaid'
let mermaidRenderButtonText = sharedEditorStrings('zh-Hans', 'ctrl').mermaidRender
let frontMatterStrings = sharedEditorStrings('zh-Hans', 'ctrl')
let editorSharedStrings = frontMatterStrings
let formulaInputAssistantText = frontMatterStrings.formulaInputAssistant
let codeHighlightVisible = false
let codeBlockLanguageRequested: ((position: number, language: string) => void) | null = null
let copyCodeBlockRequested: ((text: string) => void) | null = null

export function setCodeBlockControlHandlers(handlers: {
  editLanguage?: (position: number, language: string) => void
  copyCode?: (text: string) => void
}): void {
  codeBlockLanguageRequested = handlers.editLanguage ?? null
  copyCodeBlockRequested = handlers.copyCode ?? null
}

const markdownEmojiAliases: Record<string, string> = {
  '+1': '👍',
  '-1': '👎',
  angry: '😠',
  blush: '😊',
  clap: '👏',
  coffee: '☕',
  confused: '😕',
  cry: '😢',
  eyes: '👀',
  fire: '🔥',
  grin: '😁',
  heart: '❤️',
  joy: '😂',
  laughing: '😆',
  muscle: '💪',
  ok_hand: '👌',
  poop: '💩',
  pray: '🙏',
  rocket: '🚀',
  sad: '😞',
  scream: '😱',
  smile: '😄',
  sob: '😭',
  star: '⭐',
  tada: '🎉',
  thinking: '🤔',
  thumbsup: '👍',
  wave: '👋',
  wink: '😉',
}

function buildMarkdownEmojiDecorations(doc: any): DecorationSet {
  const decorations: Decoration[] = []

  const visit = (node: any, position: number, insideCode: boolean, isDocument = false): void => {
    const nodeIsCode = insideCode || node.type.name === 'codeBlock' || node.type.name === 'code'
    const textIsCode = node.marks?.some((mark: any) => mark.type.name === 'code') === true
    if (node.isText && !nodeIsCode && !textIsCode && node.text) {
      const text = node.text as string
      const pattern = /:([a-z0-9_+\-]+):/gi
      let match: RegExpExecArray | null
      while ((match = pattern.exec(text)) !== null) {
        const alias = match[1]?.toLowerCase()
        const emoji = alias ? markdownEmojiAliases[alias] : undefined
        const previous = match.index > 0 ? text[match.index - 1] : undefined
        if (!emoji || (previous && !/[\s([{"']/.test(previous))) continue

        decorations.push(Decoration.inline(
          position + match.index,
          position + match.index + match[0].length,
          { class: 'markleaf-emoji', 'data-emoji': emoji },
        ))
      }
      return
    }

    if (!node.content) return
    node.forEach((child: any, offset: number) => {
      visit(child, position + offset + (isDocument ? 0 : 1), nodeIsCode)
    })
  }

  visit(doc, 0, false, true)
  return DecorationSet.create(doc, decorations)
}

const cjkSpacingKey = new PluginKey<DecorationSet>('markleaf-cjk-auto-spacing')
const isCjkSpacingCharacter = /[\u2e80-\u9fff\uf900-\ufaff\u3040-\u30ff\uac00-\ud7af]/u
const isLatinSpacingCharacter = /[A-Za-z0-9]/

function cjkSpacingIn(doc: ProseMirrorNode, from: number, to: number): Decoration[] {
  const decorations: Decoration[] = []
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.type.name === 'codeBlock' || node.type.name === 'code') return false
    if (!node.isText || !node.text || node.marks.some(mark => mark.type.name === 'code')) return
    const text = node.text, end = Math.min(text.length, to - pos)
    for (let i = Math.max(1, from - pos); i < end; i++) {
      const left = text[i - 1]!, right = text[i]!
      if (isCjkSpacingCharacter.test(left) && isLatinSpacingCharacter.test(right)
        || isLatinSpacingCharacter.test(left) && isCjkSpacingCharacter.test(right)) {
        // Inline spacing preserves a continuous DOM selection on WebKit.
        decorations.push(Decoration.inline(pos + i, pos + i + 1, { class: 'markleaf-cjk-autospace-space' }))
      }
    }
  })
  return decorations
}

function updateCjkSpacing(tr: Transaction, previous: DecorationSet): DecorationSet {
  if (!tr.docChanged) return previous
  const start = tr.before.content.findDiffStart(tr.doc.content)
  if (start === null) return previous
  let from = start, to = tr.before.content.findDiffEnd(tr.doc.content)!.b
  // A replace can also discard unchanged decorations inside its mapped range.
  // Mark-only steps have empty maps, so include the semantic difference above.
  tr.mapping.maps.forEach((map, index) => {
    const rest = tr.mapping.slice(index + 1)
    map.forEach((_oldFrom, _oldTo, newFrom, newTo) => {
      from = Math.min(from, rest.map(newFrom, -1))
      to = Math.max(to, rest.map(newTo, 1))
    })
  })
  from = Math.max(0, from - 1)
  to = Math.min(tr.doc.content.size, to + 2)
  const mapped = previous.map(tr.mapping, tr.doc)
  const touched = mapped.find(from, to).filter(d => d.from >= from && d.from < to)
  return mapped.remove(touched).add(tr.doc, cjkSpacingIn(tr.doc, from, to))
}

function projectedCjkSpacing(state: EditorState, base: DecorationSet): DecorationSet {
  const fallbackRanges = typographyFallbackParagraphRanges(state)
  const managed = [...typographyPlannedParagraphRanges(state), ...fallbackRanges]
  if (!managed.length) return base
  const removed = managed.flatMap(range => base.find(range.from, range.to).filter(d => d.from >= range.from && d.from <= range.to))
  const decorations: Decoration[] = []
  for (const range of fallbackRanges) {
    const text = state.doc.textBetween(range.from, range.to, '', '') as string
    // Own a boundary gap on the preceding CJK character or complete Latin
    // token. It cannot indent the next line, and a Latin word remains one
    // shaping run. Native text-autospace cannot reliably cross inline spans
    // in WKWebView, including otherwise unstyled decoration spans.
    const boundaries = /\p{Script=Han}\p{M}*(?=[\p{Script=Latin}\p{N}])|[\p{Script=Latin}\p{M}\p{N}]+(?:['’_.:/-][\p{Script=Latin}\p{M}\p{N}]+)*(?=\p{Script=Han})/gu
    for (const match of text.matchAll(boundaries)) {
      const to = range.from + match.index + match[0].length
      const preceding = state.doc.resolve(to).nodeBefore
      // A decoration crossing marks renders as multiple spans. Own only the
      // final existing text run, so its padding is applied exactly once.
      const from = Math.max(range.from + match.index, to - (preceding?.isText ? preceding.nodeSize : match[0].length))
      decorations.push(Decoration.inline(from, to,
        { class: 'markleaf-cjk-autospace-trailing-space' }))
    }
  }
  return base.remove(removed).add(state.doc, decorations)
}

const MarkdownEmoji = Extension.create({
  name: 'markleafMarkdownEmoji',
  addProseMirrorPlugins() {
    const key = new PluginKey<DecorationSet>('markleaf-markdown-emoji')
    return [new Plugin({
      key,
      state: { init: (_, state) => buildMarkdownEmojiDecorations(state.doc),
        apply: (tr, previous) => tr.docChanged ? buildMarkdownEmojiDecorations(tr.doc) : previous },
      props: { decorations: state => key.getState(state) },
    })]
  },
})

const CjkAutoSpacing = Extension.create({
  name: 'markleafCjkAutoSpacing',
  addProseMirrorPlugins() {
    let viewCache: { base: DecorationSet; projection: unknown; result: DecorationSet } | undefined
    return [new Plugin({
      key: cjkSpacingKey,
      state: { init: (_, state) => DecorationSet.create(state.doc, cjkSpacingIn(state.doc, 0, state.doc.content.size)),
        apply: updateCjkSpacing },
      props: { decorations: state => {
        const base = cjkSpacingKey.getState(state)!
        const projection = typographyProjectionKey.getState(state)
        if (!projection?.enabled) return base
        if (viewCache?.base === base && viewCache.projection === projection) return viewCache.result
        const result = projectedCjkSpacing(state, base)
        viewCache = { base, projection, result }
        return result
      } },
    })]
  },
})

export function setEditorSharedStrings(
  strings: SharedEditorStrings,
): void {
  editorSharedStrings = strings
  mermaidRenderButtonText = strings.mermaidRender
  frontMatterStrings = { ...frontMatterStrings, ...strings }
  formulaInputAssistantText = strings.formulaInputAssistant
  for (const language of document.querySelectorAll<HTMLButtonElement>('.markleaf-code-block-language-empty')) {
    language.dataset.placeholder = strings.declareLanguage
    language.setAttribute('aria-label', strings.declareLanguage)
  }
  for (const container of document.querySelectorAll<HTMLElement>('.markleaf-front-matter')) {
    const toggle = container.querySelector<HTMLButtonElement>('.markleaf-front-matter-toggle')
    const toggleError = container.querySelector<HTMLElement>('.markleaf-front-matter-toggle-error')
    const hide = container.querySelector<HTMLButtonElement>('.markleaf-front-matter-hide')
    const status = container.querySelector<HTMLElement>('.markleaf-front-matter-status')
    if (toggle) {
      const invalid = container.classList.contains('markleaf-front-matter-invalid')
      const label = invalid ? frontMatterStrings.frontMatterInvalid : frontMatterStrings.frontMatterTitle
      toggle.title = label
      toggle.setAttribute('aria-label', label)
    }
    if (toggleError) toggleError.textContent = frontMatterStrings.frontMatterInvalid
    if (hide) hide.textContent = frontMatterStrings.frontMatterHide
    if (status) {
      const invalid = container.classList.contains('markleaf-front-matter-invalid')
      status.textContent = invalid ? frontMatterStrings.frontMatterInvalid : frontMatterStrings.frontMatterValid
      if (!invalid) status.title = frontMatterStrings.frontMatterValid
    }
  }
}

function validateFrontMatter(raw: string): string | null {
  try {
    const document = parseDocument(raw, { prettyErrors: true, strict: true })
    return document.errors[0]?.message ?? null
  } catch (error) {
    return error instanceof Error ? error.message : String(error)
  }
}

const MarkdownFrontMatter = Node.create({
  name: 'frontMatter',
  group: 'block',
  content: 'text*',
  marks: '',
  code: true,
  selectable: true,
  isolating: true,

  parseHTML() {
    return [{ tag: 'div[data-markleaf-front-matter]' }]
  },

  renderHTML({ HTMLAttributes }: any) {
    return ['div', { 'data-markleaf-front-matter': '1', ...HTMLAttributes },
      ['pre', { class: 'markleaf-front-matter-code' }, ['code', 0]]]
  },

  parseMarkdown(token: any, helpers: any) {
    const raw = String(token.text ?? '')
    return helpers.createNode('frontMatter', undefined, raw ? [helpers.createTextNode(raw)] : [])
  },

  renderMarkdown(node: any) {
    return `---\n${getNodeText(node)}\n---`
  },

  markdownTokenizer: frontMatterTokenizer,

  addNodeView() {
    return ({ node }) => {
      const container = document.createElement('div')
      container.className = 'markleaf-front-matter markleaf-front-matter-collapsed'

      const toggle = document.createElement('button')
      toggle.type = 'button'
      toggle.className = 'markleaf-front-matter-toggle'
      toggle.contentEditable = 'false'

      const toggleIcon = document.createElement('span')
      toggleIcon.className = 'markleaf-front-matter-toggle-icon'
      // 信息图标（Segoe 的 Info）：macOS/Android 没有 Segoe 图标字体，私有区码位会回退成
      // 无关的系统字形，所以用内联 SVG；Windows 保留 Segoe 图标，同代码块复制按钮。
      if (document.documentElement.classList.contains('markleaf-host-macos')
        || document.documentElement.classList.contains('markleaf-host-android')) {
        toggleIcon.innerHTML =
          '<svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">' +
          '<circle cx="8" cy="8" r="6.25" stroke="currentColor" stroke-width="1.5"/>' +
          '<path d="M8 7.25V11.25" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>' +
          '<circle cx="8" cy="4.75" r="0.9" fill="currentColor"/>' +
          '</svg>'
      } else {
        toggleIcon.textContent = '\ue946'
      }

      const toggleError = document.createElement('span')
      toggleError.className = 'markleaf-front-matter-toggle-error'
      toggleError.textContent = frontMatterStrings.frontMatterInvalid
      toggle.append(toggleIcon, toggleError)
      toggle.title = frontMatterStrings.frontMatterTitle
      toggle.setAttribute('aria-label', frontMatterStrings.frontMatterTitle)

      const panel = document.createElement('div')
      panel.className = 'markleaf-front-matter-panel'

      const status = document.createElement('span')
      status.className = 'markleaf-front-matter-status'

      const hide = document.createElement('button')
      hide.type = 'button'
      hide.className = 'markleaf-front-matter-hide'
      hide.contentEditable = 'false'
      hide.textContent = frontMatterStrings.frontMatterHide

      const codeBlock = document.createElement('pre')
      codeBlock.className = 'markleaf-front-matter-code'

      const code = document.createElement('code')

      code.className = 'markleaf-front-matter-editor'
      code.spellcheck = false

      const updateStatus = (raw: string) => {
        const error = validateFrontMatter(raw)
        container.classList.toggle('markleaf-front-matter-invalid', error !== null)
        status.textContent = error ? frontMatterStrings.frontMatterInvalid : frontMatterStrings.frontMatterValid
        status.title = error ?? frontMatterStrings.frontMatterValid
        const toggleLabel = error ? frontMatterStrings.frontMatterInvalid : frontMatterStrings.frontMatterTitle
        toggleError.textContent = frontMatterStrings.frontMatterInvalid
        toggle.title = toggleLabel
        toggle.setAttribute('aria-label', toggleLabel)
      }

      const stopControlMouseDown = (event: MouseEvent) => {
        event.preventDefault()
        event.stopPropagation()
      }

      toggle.addEventListener('mousedown', stopControlMouseDown)
      toggle.addEventListener('click', (event) => {
        event.preventDefault()
        event.stopPropagation()
        container.classList.remove('markleaf-front-matter-collapsed')
      })
      hide.addEventListener('mousedown', stopControlMouseDown)
      hide.addEventListener('click', (event) => {
        event.preventDefault()
        event.stopPropagation()
        container.classList.add('markleaf-front-matter-collapsed')
      })

      codeBlock.append(code)
      panel.append(codeBlock, status, hide)
      container.append(toggle, panel)
      updateStatus(node.textContent)

      return {
        dom: container,
        contentDOM: code,
        update: (updatedNode: any) => {
          if (updatedNode.type.name !== 'frontMatter') return false
          hide.textContent = frontMatterStrings.frontMatterHide
          updateStatus(updatedNode.textContent)
          return true
        },
        stopEvent: (event: Event) => toggle.contains(event.target as globalThis.Node)
          || hide.contains(event.target as globalThis.Node),
        ignoreMutation: (mutation) => {
          const target = mutation.target
          if (target === code || code.contains(target)) return false
          return container.contains(target)
        },
      }
    }
  },

  addKeyboardShortcuts() {
    const deleteEmptyFrontMatter = () => {
      const { $from, empty } = this.editor.state.selection
      if (!empty || $from.parent.type.name !== 'frontMatter' || $from.parent.textContent.length > 0) return false
      const position = $from.before()
      this.editor.view.dispatch(this.editor.state.tr.delete(position, position + $from.parent.nodeSize))
      return true
    }
    return {
      Backspace: deleteEmptyFrontMatter,
      Delete: deleteEmptyFrontMatter,
    }
  },
})

const MarkdownShortcuts = Extension.create({
  name: 'markleafMarkdownShortcuts',
  priority: 120,
  addKeyboardShortcuts() {
    return {
      // Shift+Enter 在同一段落中插入硬换行，Markdown 序列化为单个换行
      // （带 Markdown 硬换行所需的行尾空格），不会生成空段落。
      'Shift-Enter': () => useShiftEnterHardBreak
        ? this.editor.commands.setHardBreak()
        : this.editor.commands.splitBlock(),
    }
  },
  addProseMirrorPlugins() {
    return [new Plugin({
      props: {
        handleTextInput: (view, _from, to, text) => {
          if (text !== '=' && text !== '-') return false
          const level = text === '=' ? 1 : 2
          const tr = convertSetextHeading(view.state, to, text, level, text)
          if (!tr) return false
          view.dispatch(tr)
          return true
        },
      },
    })]
  },
  addInputRules() {
    return [
      new InputRule({
        find: /^ {4}$/,
        handler: ({ state, range }) => {
          const $from = state.doc.resolve(range.to)
          const codeBlock = state.schema.nodes.codeBlock
          if (!codeBlock || $from.parent.type.name !== 'paragraph' || range.from !== $from.start()) {
            return null
          }
          state.tr
            .delete(range.from, range.to)
            .setBlockType(range.from, range.from, codeBlock)
        },
      }),
      new InputRule({
        find: /^>\s$/,
        handler: ({ state, range }) => {
          const tr = state.tr.delete(range.from, range.to)
          const $start = tr.doc.resolve(range.from)
          const blockRange = $start.blockRange()
          const blockquote = state.schema.nodes.blockquote
          if (!blockquote || !blockRange) return null
          tr.wrap(blockRange, [{ type: blockquote }])
        },
      }),
    ]
  },
})

const MarkdownBold = Bold.extend({
  renderMarkdown(node: any, helpers: any) {
    const marker = markdownEmphasisMarker === 'underscore' ? '__' : '**'
    return `${marker}${helpers.renderChildren(node)}${marker}`
  },
})

const MarkdownItalic = Italic.extend({
  renderMarkdown(node: any, helpers: any) {
    const marker = markdownEmphasisMarker === 'underscore' ? '_' : '*'
    return `${marker}${helpers.renderChildren(node)}${marker}`
  },
})

const MarkdownCodeBlock = CodeBlock.extend({
  renderHTML({ node, HTMLAttributes }: any) {
    const language = typeof node.attrs?.language === 'string'
      ? node.attrs.language.trim()
      : ''
    const attributes = language.length > 0
      ? { ...HTMLAttributes, 'data-language': language }
      : HTMLAttributes
    const codeAttributes = language.length > 0
      ? { 'data-language': language }
      : {}
    return ['pre', attributes, ['code', codeAttributes, 0]]
  },
  renderMarkdown(node: any, helpers: any) {
    const markerCharacter = markdownCodeFence === 'tilde' ? '~' : '`'
    const content = node.content ? helpers.renderChildren(node.content) : ''
    const runs = content.match(markerCharacter === '`' ? /`+/g : /~+/g) ?? []
    const fenceLength = Math.max(3, ...runs.map((run: string) => run.length + 1))
    const fence = markerCharacter.repeat(fenceLength)
    const language = node.attrs?.language || ''
    return `${fence}${language}\n${content}\n${fence}`
  },
})

const MarkdownListItem = ListItem.extend({
  renderMarkdown(node: any, helpers: any, context: any) {
    return renderNestedMarkdownContent(node, helpers, (current: any) => {
      if (current.parentType === 'bulletList') {
        const marker = markdownBulletMarker === 'asterisk'
          ? '*' : markdownBulletMarker === 'plus' ? '+' : '-'
        return `${marker} `
      }
      if (current.parentType === 'orderedList') {
        const start = current.meta?.parentAttrs?.start || 1
        const type = current.meta?.parentAttrs?.type as string | undefined
        const index = start - 1 + (current.index || 0)
        return getListMarker(type, index, '. ')
      }
      return '- '
    }, context)
  },
})

function convertSetextHeading(
  state: any,
  insertionPosition: number,
  marker: '=' | '-',
  level: 1 | 2,
  pendingText = '',
): any | null {
  const $from = state.doc.resolve(insertionPosition)
  const parent = $from.parent
  const heading = state.schema.nodes.heading
  if (!heading || parent.type.name !== 'paragraph') return null

  let offset = 0
  let hardBreakOffset = -1
  let markerText = ''
  parent.forEach((node: any) => {
    if (node.type.name === 'hardBreak') {
      hardBreakOffset = offset
      markerText = ''
    }
    else if (hardBreakOffset >= 0) {
      if (!node.isText) {
        markerText = ''
        hardBreakOffset = -1
      }
      else {
        markerText += node.text ?? ''
      }
    }
    offset += node.nodeSize
  })

  const completeMarker = markerText + pendingText
  if (hardBreakOffset <= 0 || completeMarker.length < 3
    || [...completeMarker].some(character => character !== marker)) {
    return null
  }

  const blockStart = $from.start()
  const hardBreakPosition = blockStart + hardBreakOffset
  const tr = state.tr
  tr
    .delete(hardBreakPosition, insertionPosition)
    .setBlockType(blockStart, blockStart, heading, { level })
    .setSelection(TextSelection.create(tr.doc, hardBreakPosition))
  return tr
}

function addMarkToTextNodes(tr: any, from: number, to: number, mark: any): void {
  tr.doc.nodesBetween(from, to, (node: any, position: number) => {
    if (!node.isText) {
      // 原子节点内部的文本不是正文，不能被反向输入的文字格式覆盖。
      if (node.type.name === 'mathInline'
        || node.type.name === 'mathBlock'
        || node.type.name === 'image'
        || node.type.name === 'mermaid') return false
      return true
    }
    const start = Math.max(from, position)
    const end = Math.min(to, position + node.nodeSize)
    if (end > start) tr.addMark(start, end, mark)
    return true
  })
}

const MarkdownHighlight = Mark.create({
  name: 'highlight',
  inclusive: true,

  parseHTML() {
    return [{ tag: 'mark' }]
  },

  renderHTML({ HTMLAttributes }: { HTMLAttributes: Record<string, string> }) {
    return ['mark', HTMLAttributes, 0]
  },

  parseMarkdown(token: any, helpers: any) {
    return helpers.applyMark('highlight', helpers.parseInline(token.tokens || []))
  },

  renderMarkdown(node: any, helpers: any) {
    return `==${helpers.renderChildren(node.content || [])}==`
  },

  markdownTokenizer: highlightTokenizer,
})

const ALERT_TYPES = ['NOTE', 'TIP', 'IMPORTANT', 'WARNING', 'CAUTION'] as const
type AlertType = typeof ALERT_TYPES[number]

const MarkdownAlert = Node.create({
  name: 'alert',
  group: 'block',
  content: 'block+',
  defining: true,

  addAttributes() {
    return {
      type: {
        default: 'NOTE',
        parseHTML: (element: HTMLElement) => element.getAttribute('data-markleaf-alert') ?? 'NOTE',
        renderHTML: (attributes: Record<string, unknown>) => ({
          'data-markleaf-alert': attributes.type ?? 'NOTE',
        }),
      },
    }
  },

  parseHTML() {
    return [{ tag: 'div[data-markleaf-alert]' }]
  },

  renderHTML({ node, HTMLAttributes }: any) {
    const type = String(node.attrs?.type ?? 'NOTE').toLowerCase()
    return ['div', { ...HTMLAttributes, class: `markleaf-alert markleaf-alert-${type}` }, 0]
  },

  parseMarkdown(token: any, helpers: any) {
    const type = String(token.alertType ?? 'NOTE').toUpperCase()
    if (!(ALERT_TYPES as readonly string[]).includes(type)) return null
    const content = helpers.parseBlockChildren(token.tokens ?? [])
    return helpers.createNode('alert', { type }, content.length > 0 ? content : [helpers.createNode('paragraph', undefined, [])])
  },

  renderMarkdown(node: any, helpers: any) {
    const type = String(node.attrs?.type ?? 'NOTE').toUpperCase()
    const body = helpers.renderChildren(node.content ?? [], '\n\n').trim()
    const lines = body ? body.split('\n') : ['']
    return [`> [!${type}]`, ...lines.map((line: string) => `> ${line}`)].join('\n')
  },

  markdownTokenizer: alertTokenizer,

  addCommands(): any {
    return {
      setAlert: (type: AlertType) => ({ commands, state }: any) => {
        const normalized = ALERT_TYPES.includes(type) ? type : 'NOTE'
        for (let depth = state.selection.$from.depth; depth > 0; depth -= 1) {
          if (state.selection.$from.node(depth).type.name === 'alert') {
            return commands.updateAttributes('alert', { type: normalized })
          }
        }
        return commands.wrapIn('alert', { type: normalized })
      },
    }
  },
})

function getListItemTypeAtSelection(editor: Editor): 'listItem' | 'taskItem' | null {
  const { $from } = editor.state.selection
  for (let depth = $from.depth; depth > 0; depth -= 1) {
    const nodeName = $from.node(depth).type.name
    if (nodeName === 'taskItem') return 'taskItem'
    if (nodeName === 'listItem') return 'listItem'
  }
  return null
}

function indentListItem(editor: Editor): boolean {
  if (!editor.isEditable) return false
  const listItemType = getListItemTypeAtSelection(editor)
  return listItemType ? editor.chain().focus().sinkListItem(listItemType).run() : false
}

function outdentListItem(editor: Editor): boolean {
  if (!editor.isEditable) return false
  const listItemType = getListItemTypeAtSelection(editor)
  return listItemType ? editor.chain().focus().liftListItem(listItemType).run() : false
}

function splitEmptyListItem(editor: Editor): boolean {
  if (exitBlockOnEmptyEnter) return false
  if (!editor.isEditable) return false

  const { selection } = editor.state
  if (!selection.empty) return false

  const { $from } = selection
  if ($from.parent.type.name !== 'paragraph' || $from.parent.content.size !== 0) return false

  let itemDepth = -1
  for (let depth = $from.depth - 1; depth > 0; depth -= 1) {
    const name = $from.node(depth).type.name
    if (name === 'listItem' || name === 'taskItem') {
      itemDepth = depth
      break
    }
  }
  if (itemDepth < 1) return false

  const list = $from.node(itemDepth - 1)
  if (!['bulletList', 'orderedList', 'taskList'].includes(list.type.name)) return false

  const item = $from.node(itemDepth)
  // 仅处理真正的空行；带有嵌套列表的项目仍交给 Tiptap 默认逻辑处理。
  if (item.childCount !== 1 || item.firstChild?.type.name !== 'paragraph') return false

  const itemPosition = $from.before(itemDepth)
  const insertPosition = itemPosition + item.nodeSize
  const newItem = item.type.createAndFill(item.attrs)
  if (!newItem) return false

  const transaction = editor.state.tr.insert(insertPosition, newItem)
  transaction.setSelection(TextSelection.near(transaction.doc.resolve(insertPosition + 2)))
  editor.view.dispatch(transaction.scrollIntoView())
  return true
}

function preserveTrailingEmptyBlock(editor: Editor): boolean {
  if (exitBlockOnEmptyEnter || !editor.isEditable) return false

  const { selection } = editor.state
  if (!selection.empty) return false
  const { $from } = selection

  // Tiptap 的代码块在末尾连续回车时会调用 exitCode。未启用退出选项时，
  // 始终优先插入代码换行，保留当前代码块。
  if ($from.parent.type.name === 'codeBlock'
    && $from.parentOffset === $from.parent.content.size
    && $from.parent.textContent.endsWith('\n\n')) {
    return editor.commands.command(({ state, dispatch }) => {
      const transaction = state.tr.insertText('\n')
      dispatch?.(transaction.scrollIntoView())
      return true
    })
  }

  if ($from.parent.type.name !== 'paragraph' || $from.parent.content.size !== 0) return false

  let containerDepth = -1
  for (let depth = $from.depth - 1; depth > 0; depth -= 1) {
    if (['blockquote', 'alert'].includes($from.node(depth).type.name)) {
      containerDepth = depth
      break
    }
  }
  if (containerDepth < 1) return false

  const paragraphDepth = $from.depth
  const paragraphIndex = $from.index(containerDepth)
  const container = $from.node(containerDepth)
  if (paragraphIndex !== container.childCount - 1) return false

  const paragraph = editor.state.schema.nodes.paragraph?.createAndFill()
  if (!paragraph) return false
  const insertPosition = $from.after(paragraphDepth)
  const transaction = editor.state.tr.insert(insertPosition, paragraph)
  transaction.setSelection(TextSelection.near(transaction.doc.resolve(insertPosition + 1)))
  editor.view.dispatch(transaction.scrollIntoView())
  return true
}

// Tiptap 默认会在末尾空块回车时退出。未启用该行为时，保留当前空块并继续创建内容。
const EmptyBlockEnter = Extension.create({
  name: 'markleafEmptyBlockEnter',
  priority: 110,
  addKeyboardShortcuts() {
    return {
      Enter: () => splitEmptyListItem(this.editor) || preserveTrailingEmptyBlock(this.editor),
    }
  },
})

// macOS inherited spell checking from the editable document root. Code fences
// are usually identifiers and commands, so the host opt-in controls node
// decorations instead of permanently changing the code block schema.
const CodeBlockSpellcheck = Extension.create({
  name: 'markleafCodeBlockSpellcheck',
  addProseMirrorPlugins() {
    return [new Plugin({
      props: {
        decorations(state) {
          if (codeBlockSpellcheck) return DecorationSet.empty

          const decorations: Decoration[] = []
          state.doc.descendants((node, position) => {
            if (node.type.name !== 'codeBlock') return
            decorations.push(Decoration.node(
              position,
              position + node.nodeSize,
              { spellcheck: 'false' },
            ))
          })
          return decorations.length > 0
            ? DecorationSet.create(state.doc, decorations)
            : DecorationSet.empty
        },
      },
    })]
  },
})

function runCodeFormattingShortcut(editor: Editor): boolean {
  if (editor.isEditable && editor.isActive('code') && !editor.state.selection.empty) {
    return normalizeCurrentInlineCode(editor)
  }
  const current = getCurrentCodeBlock(editor)
  const hasCodeSelection = !editor.state.selection.empty
    && editor.state.selection.$from.sameParent(editor.state.selection.$to)
    && editor.state.selection.$from.parent.type.name === 'codeBlock'
  if (editor.isEditable && current && hasCodeSelection && isFormatterSupportedLanguage(current.language)) {
    void formatSelectedCodeBlock(editor)
    return true
  }
  if (!editor.isEditable || !current || !isFormatterSupportedLanguage(current.language)) {
    return false
  }
  void formatCurrentCodeBlock(editor)
  return true
}

function getSelectedCodeLineOffsets(
  parentText: string,
  fromOffset: number,
  toOffset: number,
): number[] {
  const start = Math.max(0, Math.min(fromOffset, toOffset))
  const end = Math.max(start, Math.max(fromOffset, toOffset))
  const lastCoveredOffset = Math.max(start, end - 1)
  const offsets = [parentText.lastIndexOf('\n', start - 1) + 1]
  let newline = parentText.indexOf('\n', offsets[0])
  while (newline >= 0 && newline + 1 <= lastCoveredOffset) {
    offsets.push(newline + 1)
    newline = parentText.indexOf('\n', newline + 1)
  }
  return offsets
}

function getCodeBlockSelection(editor: Editor) {
  const { selection } = editor.state
  const { $from, $to } = selection
  if ($from.parent.type.name !== 'codeBlock' || !$from.sameParent($to)) return null
  const fromOffset = Math.min($from.parentOffset, $to.parentOffset)
  const toOffset = Math.max($from.parentOffset, $to.parentOffset)
  return {
    $from,
    parent: $from.parent,
    parentStart: $from.start($from.depth),
    lineOffsets: getSelectedCodeLineOffsets($from.parent.textContent, fromOffset, toOffset),
  }
}

const CodeFormattingShortcuts = Extension.create({
  name: 'markleafCodeFormattingShortcuts',

  addKeyboardShortcuts() {
    return {
      'Shift-Alt-f': () => runCodeFormattingShortcut(this.editor),
      'Shift-Alt-F': () => runCodeFormattingShortcut(this.editor),
    }
  },
})

/// 可视化编辑器中的 Tab：列表项执行结构化缩进，普通文本块插入两个空格。
/// 表格仍交给表格扩展处理，以保留单元格间跳转行为。
const VisualIndent = Extension.create({
  name: 'markleafVisualIndent',
  addKeyboardShortcuts() {
    return {
      Tab: () => {
        if (!this.editor.isEditable) return false
        if (getListItemTypeAtSelection(this.editor)) return indentListItem(this.editor)
        const codeSelection = getCodeBlockSelection(this.editor)
        if (codeSelection) {
          const transaction = codeSelection.lineOffsets
            .slice()
            .reverse()
            .reduce(
              (current, lineOffset) => current.insertText(
                VISUAL_INDENT,
                codeSelection.parentStart + lineOffset,
                codeSelection.parentStart + lineOffset,
              ),
              this.editor.state.tr,
            )
          transaction.setSelection(this.editor.state.selection.map(transaction.doc, transaction.mapping))
          this.editor.view.dispatch(transaction.scrollIntoView())
          return true
        }
        const { $from } = this.editor.state.selection
        for (let depth = $from.depth; depth > 0; depth -= 1) {
          const nodeName = $from.node(depth).type.name
          if (nodeName === 'table' || nodeName === 'tableRow'
            || nodeName === 'tableCell' || nodeName === 'tableHeader') {
            return false
          }
        }
        if ($from.parent.type.name !== 'paragraph' && $from.parent.type.name !== 'heading') {
          return false
        }
        if (this.editor.state.selection.empty
          && $from.parent.type.name === 'paragraph'
          && $from.parentOffset === 0) {
          return this.editor.chain().focus().setNode('codeBlock').run()
        }
        const blockStart = $from.start($from.depth)
        return this.editor.chain()
          .focus()
          .insertContentAt({ from: blockStart, to: blockStart }, VISUAL_INDENT)
          .run()
      },
      'Shift-Tab': () => {
        if (!this.editor.isEditable) return false
        if (getListItemTypeAtSelection(this.editor)) return outdentListItem(this.editor)
        const codeSelection = getCodeBlockSelection(this.editor)
        if (codeSelection) {
          const text = codeSelection.parent.textContent
          const removableOffsets = codeSelection.lineOffsets.filter((lineOffset) => (
            text.slice(lineOffset, lineOffset + VISUAL_INDENT.length) === VISUAL_INDENT
          ))
          if (removableOffsets.length === 0) return false
          const transaction = removableOffsets
            .slice()
            .reverse()
            .reduce(
              (current, lineOffset) => current.delete(
                codeSelection.parentStart + lineOffset,
                codeSelection.parentStart + lineOffset + VISUAL_INDENT.length,
              ),
              this.editor.state.tr,
            )
          transaction.setSelection(this.editor.state.selection.map(transaction.doc, transaction.mapping))
          this.editor.view.dispatch(transaction.scrollIntoView())
          return true
        }
        const { $from } = this.editor.state.selection
        for (let depth = $from.depth; depth > 0; depth -= 1) {
          const nodeName = $from.node(depth).type.name
          if (nodeName === 'table' || nodeName === 'tableRow'
            || nodeName === 'tableCell' || nodeName === 'tableHeader') {
            return false
          }
        }
        if ($from.parent.type.name !== 'paragraph' && $from.parent.type.name !== 'heading') {
          return false
        }
        const blockStart = $from.start($from.depth)
        if (!this.editor.state.doc.textBetween(blockStart, blockStart + VISUAL_INDENT.length, '')
          .startsWith(VISUAL_INDENT)) {
          return false
        }
        return this.editor.chain()
          .focus()
          .deleteRange({ from: blockStart, to: blockStart + VISUAL_INDENT.length })
          .run()
      },
    }
  },
})

const FindHighlight = Extension.create({
  name: 'markleafFindHighlight',
  addProseMirrorPlugins() {
    return [new Plugin({
      key: findHighlightKey,
      state: {
        init: (): FindHighlightState => ({ matches: [], current: -1 }),
        apply(transaction, previous): FindHighlightState {
          const update = transaction.getMeta(findHighlightKey) as FindHighlightState | undefined
          if (update) return update
          if (!transaction.docChanged) return previous
          return { matches: [], current: -1 }
        },
      },
      props: {
        decorations(state) {
          const highlight = findHighlightKey.getState(state) ?? { matches: [], current: -1 }
          return DecorationSet.create(state.doc, highlight.matches.map((match, index) => Decoration.inline(
            match.from,
            match.to,
            { class: index === highlight.current
              ? 'markleaf-find-match markleaf-find-match-current'
              : 'markleaf-find-match' },
          )))
        },
      },
    })]
  },
})

/// 判断当前选区是否为表格单元格选区。宿主适配层无法直接 import
/// prosemirror-tables 的 CellSelection（依赖树隔离），统一经内核导出判定。
export function isCellSelection(selection: unknown): boolean {
  return selection instanceof CellSelection
}

const themedSelectionKey = new PluginKey('markleaf-themed-selection')

const formatPreviewMarkByCommand: Record<string, string> = {
  toggleBold: 'bold',
  toggleItalic: 'italic',
  toggleUnderline: 'underline',
  toggleStrike: 'strike',
  toggleHighlight: 'highlight',
}

function formatPreviewStyle(state: Editor['state'], editable: boolean, command: string, from = state.selection.from, to = state.selection.to): { style: string; state: 'add' | 'remove' } | null {
  const markName = formatPreviewMarkByCommand[command]
  if (!markName || !editable || from >= to) return null
  const markType = state.schema.marks[markName]
  if (!markType) return null
  const active = state.doc.rangeHasMark(from, to, markType)
  switch (command) {
    case 'toggleBold': return { style: `font-weight: ${active ? 'normal' : '700'} !important`, state: active ? 'remove' : 'add' }
    case 'toggleItalic': return { style: `font-style: ${active ? 'normal' : 'italic'} !important`, state: active ? 'remove' : 'add' }
    case 'toggleUnderline': return { style: `text-decoration-line: ${active ? 'none' : 'underline'} !important`, state: active ? 'remove' : 'add' }
    case 'toggleStrike': return { style: `text-decoration-line: ${active ? 'none' : 'line-through'} !important`, state: active ? 'remove' : 'add' }
    case 'toggleHighlight': return { style: `background-color: ${active ? 'transparent' : 'var(--highlight, #FFF36D)'} !important`, state: active ? 'remove' : 'add' }
    default: return null
  }
}

const FormatPreview = Extension.create({
  name: 'markleafFormatPreview',
  addProseMirrorPlugins() {
    return [new Plugin<FormatPreviewState>({
      key: formatPreviewKey,
      view(view) {
        const update = () => view.dom.classList.toggle('markleaf-format-preview-active', Boolean(formatPreviewKey.getState(view.state)))
        update()
        return { update, destroy: () => view.dom.classList.remove('markleaf-format-preview-active') }
      },
      state: {
        init: () => null,
        apply(transaction, value, oldState, newState) {
          const meta = transaction.getMeta(formatPreviewKey) as FormatPreviewState | undefined
          if (meta !== undefined) return meta
          if (transaction.docChanged || !transaction.selection.eq(oldState.selection)) return null
          if (!value || value.from < 0 || value.to > newState.doc.content.size) return null
          return value
        },
      },
      props: {
        decorations(state) {
          const preview = formatPreviewKey.getState(state)
          if (!preview || preview.from >= preview.to) return DecorationSet.empty
          const style = formatPreviewStyle(state, true, preview.command, preview.from, preview.to)
          if (!style) return DecorationSet.empty
          return DecorationSet.create(state.doc, [Decoration.inline(preview.from, preview.to, {
            class: `markleaf-format-preview markleaf-format-preview-${preview.command}`,
            'data-format-preview': preview.command,
            'data-format-preview-state': style.state,
            style: style.style,
          })])
        },
      },
    })]
  },
})

export function setEditorFormatPreview(editor: Editor, command: string | null): void {
  if (!command || !editor.isEditable || editor.state.selection.empty || !formatPreviewStyle(editor.state, editor.isEditable, command)) {
    editor.view.dispatch(editor.state.tr.setMeta(formatPreviewKey, null).setMeta('addToHistory', false))
    return
  }
  const { from, to } = editor.state.selection
  editor.view.dispatch(editor.state.tr
    .setMeta(formatPreviewKey, { command, from, to } satisfies FormatPreviewState)
    .setMeta('addToHistory', false))
}
const selectionHighlightName = 'markleaf-selection'

type SelectionHighlightRegistry = { highlights?: Map<string, unknown> }
type SelectionHighlightInstance = { clear: () => void; add: (range: Range) => unknown }
type SelectionHighlightConstructor = new (...ranges: Range[]) => SelectionHighlightInstance

function selectionHighlightSupport(targetWindow: Window | null): {
  registry: SelectionHighlightRegistry['highlights']
  ctor: SelectionHighlightConstructor
} | null {
  if (!targetWindow) return null
  const css = (targetWindow as unknown as { CSS?: unknown }).CSS
  if (!css || typeof css !== 'object' || !('highlights' in css)) return null
  const registry = (css as SelectionHighlightRegistry).highlights
  const candidate = (targetWindow as unknown as { Highlight?: unknown }).Highlight
  const constructor = typeof candidate === 'function'
    ? candidate as SelectionHighlightConstructor
    : undefined
  return registry && constructor ? { registry, ctor: constructor } : null
}

// 只读文档拖动期间用真实 DOM 包裹（decoration span）绘制选区：本应用的
// WKWebView 在只读文档拖动期间不渲染 ::highlight（诊断证实注册成功但屏幕
// 空白），而 span 是真实 DOM，必定绘制。拖动开始置位、松手后复位，选区
// 外观回到 Highlight。
let readOnlyDragDecoration = false

const ThemedSelection = Extension.create({
  name: 'markleafThemedSelection',
  addProseMirrorPlugins() {
    // While the browser owns an IME marked range, do not publish the editor's
    // visual selection highlight. WebKit uses the same DOM selection for the
    // composing text; painting a second CSS Highlight makes the pinyin range
    // appear as an ordinary blue selection and it grows again on each update.
    let composing = false
    return [new Plugin({
      key: themedSelectionKey,
      view(view) {
        const mount = view.dom.parentElement
        if (!mount) return {}
        const targetWindow = view.dom.ownerDocument.defaultView
        const ownerWindow = targetWindow ?? window
        const hostPlatform = (ownerWindow as Window & {
          chrome?: { webview?: { hostPlatform?: string } }
        }).chrome?.webview?.hostPlatform
        const isMacHost = hostPlatform === 'macOS'
          || view.dom.ownerDocument.documentElement.classList.contains('markleaf-host-macos')
        const isAndroidHost = hostPlatform === 'Android'
          || view.dom.ownerDocument.documentElement.classList.contains('markleaf-host-android')
        // macOS and Android use a deliberately gentle cap; Windows keeps its
        // established speed. The normalized curve below is shared by hosts.
        const maxAutoScrollSpeed = isMacHost || isAndroidHost ? 1.5 : 24
        const selectionHighlight = selectionHighlightSupport(targetWindow)
        const highlightRegistry = selectionHighlight?.registry
        const highlightCtor = selectionHighlight?.ctor
        let highlightRange: Range | null = null
        let selectionHighlightInstance = highlightCtor ? new highlightCtor() : null
        if (selectionHighlightInstance && highlightRegistry) {
          // Register an initially empty instance so the CSS Highlight name is
          // available before the first selection update. Subsequent updates
          // publish a validated candidate atomically and retire this instance
          // only after the registry points at the candidate.
          highlightRegistry.set(selectionHighlightName, selectionHighlightInstance)
        }

        const clearSelectionHighlight = () => {
          selectionHighlightInstance?.clear()
          // 同步把名称从注册表摘除：仅 instance.clear() 在 WebKit 里有
          // 一帧的绘制滞后（孤儿 Highlight Range 会被回退绘制成系统选区
          // 外观——白底黑字），表现为选区折叠后的白闪。摘除名称后该
          // highlight 立即失效，重绘时不会出现中间帧。
          highlightRegistry?.delete(selectionHighlightName)
          highlightRange = null
          // 没有 Highlight 时原生选区要重新可见，因此撤掉遮挡类。
          mount.classList.remove('markleaf-highlight-selection')
        }
        const clearNativeNodeSelection = () => {
          clearDomSelection(view.dom.ownerDocument)
          // WebKit may restore the node's DOM range during the following
          // selection-to-DOM pass. Clear once immediately and once after the
          // next frame so a rendered atom never exposes glyph-level ranges.
          window.setTimeout(() => {
            if (view.state.selection instanceof NodeSelection) {
              clearDomSelection(view.dom.ownerDocument)
            }
          }, 0)
          window.setTimeout(() => {
            if (view.state.selection instanceof NodeSelection) {
              clearDomSelection(view.dom.ownerDocument)
            }
          }, 16)
        }
        let managedDragActive = false
        let managedDragAnchor: number | null = null
        let managedDragMoved = false
        let managedDragPointer: { clientX: number; clientY: number } | null = null
        let managedDragScrollFrame = 0
        let updatingManagedDragFromScroll = false
        let managedDragScrollRemainder = 0
        let managedDragScrollDirection = 0
        const resolveDragPosition = (event: MouseEvent): { pos: number } | null => {
          const validPosition = (position: number | null | undefined): { pos: number } | null => {
            const max = view.state.doc.content.size
            return typeof position === 'number'
              && Number.isFinite(position)
              && position >= 0
              && position <= max
              ? { pos: position }
              : null
          }
          const direct = view.posAtCoords({ left: event.clientX, top: event.clientY })
          const directPosition = validPosition(direct?.pos)
          if (directPosition) return directPosition

          // `posAtCoords` can be empty in the gutter/outer whitespace around a
          // ProseMirror view. Ask the browser for its caret first, then clamp
          // the point into the document view so those pixels use the same
          // selection engine as text and table cells.
          const ownerDocument = view.dom.ownerDocument as Document & {
            caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null
            caretRangeFromPoint?: (x: number, y: number) => Range | null
          }
          try {
            const caret = ownerDocument.caretPositionFromPoint?.(event.clientX, event.clientY)
            if (caret) {
              const position = validPosition(view.posAtDOM(caret.offsetNode, caret.offset))
              if (position) return position
            }
          } catch {
            // Fall through to the range/clamped-point strategies.
          }
          try {
            const range = ownerDocument.caretRangeFromPoint?.(event.clientX, event.clientY)
            if (range?.startContainer) {
              const position = validPosition(view.posAtDOM(range.startContainer, range.startOffset))
              if (position) return position
            }
          } catch {
            // Fall through to the clamped-point strategy.
          }

          try {
            const rect = view.dom.getBoundingClientRect()
            if (rect.width > 0 && rect.height > 0) {
              const left = Math.min(Math.max(event.clientX, rect.left + 1), rect.right - 1)
              const top = Math.min(Math.max(event.clientY, rect.top + 1), rect.bottom - 1)
              const clamped = view.posAtCoords({ left, top })
              const clampedPosition = validPosition(clamped?.pos)
              if (clampedPosition) return clampedPosition
            }
          } catch {
            // Keep the current document position as a final stable fallback.
          }
          return validPosition(view.state.selection.from)
        }
        const paintSelectionHighlight = () => {
          if (composing || view.composing) {
            clearSelectionHighlight()
            return
          }
          // 浮层源码编辑器打开期间，主文档不绘制文字选区高亮：WebKit 的
          // "双击选词"范围会晚于选区钉回到达（selectionchange 异步），PM
          // 读回后重新铺出跨行 accent 高亮——正是双击公式再右键时的异常。
          // 浮层此时拥有视觉焦点，主文档任何文字高亮都视为残留。
          if (expandedSourceEditorKey.getState(view.state) !== null) {
            clearSelectionHighlight()
            return
          }
          const { from, to, empty } = view.state.selection
          if (view.state.selection instanceof NodeSelection) {
            // ProseMirror represents a node selection by selecting the node's
            // DOM contents in WebKit. For rendered atoms (especially KaTeX),
            // that native range paints individual glyph boxes and can retain
            // a stale range from the preceding text selection. NodeSelection
            // is already rendered by `.ProseMirror-selectednode`; keep the
            // native DOM selection empty instead.
            clearSelectionHighlight()
            clearNativeNodeSelection()
            return
          }
          if (view.state.selection instanceof CellSelection) {
            clearSelectionHighlight()
            clearDomSelection(view.dom.ownerDocument)
            window.setTimeout(() => {
              clearDomSelection(view.dom.ownerDocument)
            }, 0)
            return
          }
          if (!(view.state.selection instanceof TextSelection)
            && !(view.state.selection instanceof AllSelection)) {
            clearSelectionHighlight()
            return
          }
          if (empty || from === to || formatPreviewKey.getState(view.state)) {
            clearSelectionHighlight()
            return
          }
          try {
            const start = view.domAtPos(from)
            const end = view.domAtPos(to)
            const nextRange = view.dom.ownerDocument.createRange()
            nextRange.setStart(start.node, start.offset)
            nextRange.setEnd(end.node, end.offset)
            if (!highlightCtor || !highlightRegistry) {
              highlightRange = nextRange
              return
            }
            // Build the next highlight off to the side. WebKit can reject a
            // range whose endpoint lands exactly on a table-cell boundary;
            // clearing the live instance before that validation makes the
            // entire selection disappear for the frame. Publish only after
            // the candidate accepted the range, and keep the last valid
            // instance when it did not.
            const candidate = new highlightCtor()
            try {
              candidate.add(nextRange)
            } catch {
              candidate.clear()
              return
            }
            const previous = selectionHighlightInstance
            selectionHighlightInstance = candidate
            highlightRegistry.set(selectionHighlightName, candidate)
            previous?.clear()
            highlightRange = nextRange
            // Highlight 已在画：把原生选区涂成背景色，保证外观只有一层。
            mount.classList.add('markleaf-highlight-selection')
          } catch {
            // Keep the previous valid highlight. A transient invalid DOM
            // endpoint must not turn a visible selection into no selection.
          }
        }

        const finishManagedDrag = () => {
          if (!managedDragActive) return
          if (managedDragScrollFrame) {
            ownerWindow.cancelAnimationFrame(managedDragScrollFrame)
            managedDragScrollFrame = 0
          }
          managedDragScrollRemainder = 0
          managedDragScrollDirection = 0
          // The synthetic click follows mouseup in the same browser event
          // turn, before the deferred cleanup below. Publish the guard now so
          // document-pointer cannot reinterpret a drag endpoint as a click on
          // a horizontal rule (or another special block).
          if (managedDragMoved) mount.dataset.markleafManagedDrag = '1'
          // Keep the transparent native-selection shield in place until the
          // browser has delivered its final mouseup/selectionchange turn. If
          // it is removed synchronously, WebKit can briefly paint its stale
          // endpoint at a table-cell edge before the themed range settles.
          window.setTimeout(() => {
            if (!managedDragActive) return
            managedDragActive = false
            managedDragAnchor = null
            managedDragMoved = false
            managedDragPointer = null
            managedDragScrollRemainder = 0
            managedDragScrollDirection = 0
            clearDomSelection(view.dom.ownerDocument)
            // Clearing the DOM range moves the browser selection to the body.
            // Restore focus so the final TextSelection remains the insertion
            // range when the user types immediately after releasing the drag.
            view.focus()
            // focus() reruns ProseMirror's selection-to-DOM pass. Keep the
            // neutral native-selection shield in place until the next frame,
            // then hand the final selection back to WebKit. The editor-owned
            // CSS Highlight is a drag-time transport layer; keeping it after
            // mouseup makes syntax-token colors leak through as a second,
            // darker selection surface.
            window.requestAnimationFrame(() => {
              // A new drag may have started before this deferred cleanup. In
              // that case its shield belongs to the new gesture and must stay.
              if (managedDragActive) return
              const wasReadOnlyDrag = readOnlyDragDecoration
              readOnlyDragDecoration = false
              if (highlightRegistry && highlightCtor) {
                // Keep the CSS Highlight after mouseup: it is the same single,
                // text-range layer used while dragging, so the selection does
                // not change color or shape on release. focus() above let
                // WebKit rebuild the native range, so clear it again before
                // painting; the shield class then keeps the engine from
                // painting a second, block-wide surface under the Highlight.
                clearDomSelection(view.dom.ownerDocument)
                paintSelectionHighlight()
                mount.classList.remove('markleaf-managed-selection-active')
              } else {
                // Environments without CSS Custom Highlight use the
                // ProseMirror inline decoration below. Keep the DOM range
                // empty there; otherwise the fallback decoration and the
                // native selection are painted on top of each other.
                clearDomSelection(view.dom.ownerDocument)
                mount.classList.remove('markleaf-managed-selection-active')
              }
              // 复位后没有新事务的话，span 包裹会滞留在 DOM 里。补一次空
              // 事务让 decorations() 重新求值，只读文档的外观交还 Highlight。
              if (wasReadOnlyDrag) {
                view.dispatch(view.state.tr.setMeta('addToHistory', false))
              }
            })
          }, 0)
        }

        const handleManagedDragStart = (event: MouseEvent) => {
          // Read-only visual documents still need the same managed drag path.
          // Falling back to WebKit's native range there paints a block-wide
          // surface while dragging, then switches to a text-range highlight
          // on mouseup. The managed path only changes the ProseMirror
          // selection, so it is safe for read-only editors.
          if (event.button !== 0 || event.shiftKey || event.metaKey || event.ctrlKey || event.detail > 1) return
          // macOS 上按住拖动不会打断组字；拖选引擎的 dispatch 会与 marked
          // text 提交竞争，把拼音串写进正文。组字期间不接管拖选。
          if (composing || view.composing) return
          delete mount.dataset.markleafManagedDrag
          const target = event.target instanceof Element
            ? event.target
            : event.target instanceof globalThis.Node ? event.target.parentElement : null
          if (target && target !== mount && !mount.contains(target)) return
          // Links, controls and rendered atoms have their own click/selection
          // semantics. Every editable text surface—including table cells and
          // the whitespace around the document—uses this one drag engine.
          // 只读文档的 .ProseMirror 根自身也是 contenteditable="false"，
          // 若把根算进排除，只读时任何拖选都会在这里被跳过，WebKit 原生
          // 拖选就会画出整块行框。只排除文档内部嵌套的不可编辑元素。
          const excluded = target?.closest('a,button,input,select,textarea,img,.markleaf-math,.markleaf-mermaid,[contenteditable="false"],.markleaf-code-block-controls,.markleaf-expanded-source')
          if (excluded && !excluded.contains(view.dom)) return
          const resolved = resolveDragPosition(event)
          if (!resolved) return

          event.preventDefault()
          event.stopPropagation()
          const selection = TextSelection.near(view.state.doc.resolve(resolved.pos), 1)
          managedDragAnchor = selection.anchor
          managedDragActive = true
          // 置位必须在任何 dispatch 之前：decorations() 只在事务里重新求值。
          readOnlyDragDecoration = !view.editable
          managedDragPointer = { clientX: event.clientX, clientY: event.clientY }
          mount.classList.add('markleaf-managed-selection-active')
          clearSelectionHighlight()
          clearDomSelection(view.dom.ownerDocument)
          if (!selection.eq(view.state.selection)) {
            view.dispatch(view.state.tr
              .setSelection(selection)
              .setMeta('addToHistory', false))
          }
          view.focus()
          clearDomSelection(view.dom.ownerDocument)
        }

        const findDragScrollContainer = (): HTMLElement | null => {
          const ownerDocument = view.dom.ownerDocument
          const candidates: HTMLElement[] = []
          const scrollingElement = ownerDocument.scrollingElement
          if (scrollingElement instanceof HTMLElement) candidates.push(scrollingElement)
          for (let element = view.dom.parentElement; element; element = element.parentElement) {
            if (!candidates.includes(element)) candidates.push(element)
          }
          if (ownerDocument.documentElement instanceof HTMLElement
            && !candidates.includes(ownerDocument.documentElement)) {
            candidates.push(ownerDocument.documentElement)
          }
          if (ownerDocument.body && !candidates.includes(ownerDocument.body)) candidates.push(ownerDocument.body)

          for (const element of candidates) {
            if (element.scrollHeight <= element.clientHeight + 1) continue
            const overflowY = ownerWindow.getComputedStyle(element).overflowY
            if (overflowY === 'hidden' || overflowY === 'clip') continue
            return element
          }
          return candidates[0] ?? null
        }

        const autoScrollManagedDrag = () => {
          managedDragScrollFrame = 0
          if (!managedDragActive || !managedDragPointer) return

          const container = findDragScrollContainer()
          if (container) {
            const isPageScroller = container === view.dom.ownerDocument.documentElement
              || container === view.dom.ownerDocument.body
            const rect = isPageScroller
              ? { top: 0, bottom: ownerWindow.innerHeight }
              : container.getBoundingClientRect()
            const viewportHeight = Math.max(1, rect.bottom - rect.top)
            const threshold = Math.min(96, Math.max(40, viewportHeight * 0.15))
            const pointerY = managedDragPointer.clientY
            let direction = 0
            let ratio = 0
            if (pointerY < rect.top + threshold) {
              direction = -1
              ratio = Math.min(1, Math.max(0, (rect.top + threshold - pointerY) / threshold))
            } else if (pointerY > rect.bottom - threshold) {
              direction = 1
              ratio = Math.min(1, Math.max(0, (pointerY - (rect.bottom - threshold)) / threshold))
            }

            let speed = 0
            if (direction === 0) {
              managedDragScrollRemainder = 0
              managedDragScrollDirection = 0
            } else {
              // Both desktop hosts use the same linear, fractional curve.
              // Only the platform cap differs: macOS stays deliberately slow,
              // while Windows keeps its existing maximum speed. Accumulating
              // sub-pixel movement prevents integer speed buckets from making
              // a small pointer adjustment jump to a faster tier.
              if (managedDragScrollDirection !== direction) managedDragScrollRemainder = 0
              managedDragScrollDirection = direction
              managedDragScrollRemainder += maxAutoScrollSpeed * ratio
              const wholePixels = Math.floor(managedDragScrollRemainder)
              managedDragScrollRemainder -= wholePixels
              speed = direction * wholePixels
            }

            if (speed !== 0) {
              const maximum = Math.max(0, container.scrollHeight - container.clientHeight)
              const next = Math.min(maximum, Math.max(0, container.scrollTop + speed))
              if (next !== container.scrollTop) {
                container.scrollTop = next
                // Re-resolve the endpoint after scrolling so the logical
                // selection follows the line now exposed at the edge even
                // when the pointer itself has stopped moving.
                updatingManagedDragFromScroll = true
                try {
                  handleManagedDragMove({
                    buttons: 1,
                    clientX: managedDragPointer.clientX,
                    clientY: managedDragPointer.clientY,
                    preventDefault() {},
                    stopPropagation() {},
                  } as MouseEvent)
                } finally {
                  updatingManagedDragFromScroll = false
                }
              }
            }
          }

          if (managedDragActive) {
            managedDragScrollFrame = ownerWindow.requestAnimationFrame(autoScrollManagedDrag)
          }
        }

        const handleManagedDragMove = (event: MouseEvent) => {
          if (!managedDragActive || managedDragAnchor === null) return
          managedDragPointer = { clientX: event.clientX, clientY: event.clientY }
          if (event.buttons !== 1) {
            finishManagedDrag()
            return
          }
          // A simple click near the viewport edge must not scroll. Start the
          // animation only after the pointer has actually moved while held.
          managedDragMoved = true
          if (!updatingManagedDragFromScroll && !managedDragScrollFrame) {
            managedDragScrollFrame = ownerWindow.requestAnimationFrame(autoScrollManagedDrag)
          }
          event.preventDefault()
          event.stopPropagation()
          const resolved = resolveDragPosition(event)
          if (!resolved) return
          try {
            // 拖选经过块级原子节点（分割线、代码块控件等）时，posAtCoords
            // 解析到原子边界，TextSelection.between 会把端点钳回原子前的
            // 文本末尾——高亮表现为"回退到分割线"。把落在原子上的端点推进
            // 到原子之后，使拖选能够穿越块级原子。
            const skipBlockAtoms = (from: number): number => {
              let pos = from
              for (let guard = 0; guard < 32; guard++) {
                const $pos = view.state.doc.resolve(pos)
                const after = $pos.nodeAfter
                if (!after || !after.isAtom || !after.isBlock) break
                pos += after.nodeSize
              }
              return pos
            }
            const forward = resolved.pos >= managedDragAnchor
            const anchorPos = forward ? skipBlockAtoms(managedDragAnchor) : managedDragAnchor
            const endpointPos = forward ? skipBlockAtoms(resolved.pos) : resolved.pos
            const selection = TextSelection.between(
              view.state.doc.resolve(anchorPos),
              view.state.doc.resolve(endpointPos),
            )
            if (!selection.eq(view.state.selection)) {
              managedDragMoved = true
              view.dispatch(view.state.tr
                .setSelection(selection)
                .setMeta('addToHistory', false))
            }
            clearDomSelection(view.dom.ownerDocument)
          } catch {
            // A transient endpoint between rendered nodes is not a reason to
            // drop the existing selection; the next mousemove will settle it.
          }
        }
        paintSelectionHighlight()
        const handleMouseUp = () => {
          // The expanded formula/mermaid source editor owns the native DOM
          // range while it is open. The main editor may still expose a
          // NodeSelection for its anchor, but clearing that selection here
          // would also clear the floating editor's text selection.
          if (expandedSourceEditorKey.getState(view.state) !== null) return
          if (managedDragActive) {
            finishManagedDrag()
            return
          }
          // 组字期间点击（重定位光标/误触）后的选区归一化会 dispatch 事务
          // 并清写 DOM 选区，与输入法的 marked text 提交竞争——拼音重复
          // 写入正文的另一个入口。组字期间完全放手。
          if (composing || view.composing) return
          if (view.state.selection instanceof NodeSelection) {
            clearNativeNodeSelection()
            return
          }
          if (view.state.selection instanceof CellSelection) {
            clearDomSelection(view.dom.ownerDocument)
            return
          }
          // Async autoscroll and WebKit selection tracking can leave the DOM
          // selection at an older endpoint. At mouse-up, normalize both PM and
          // DOM to the same range so upward drags can reliably shrink it.
          window.setTimeout(() => {
            if (view.isDestroyed || !view.dom.isConnected) return
            const domSelection = view.dom.ownerDocument.getSelection()
            if (!domSelection || domSelection.isCollapsed) return
            const anchorNode = domSelection.anchorNode
            const focusNode = domSelection.focusNode
            if (!anchorNode || !focusNode
              || !view.dom.contains(anchorNode) || !view.dom.contains(focusNode)) return
            let anchor: number
            let head: number
            try {
              anchor = view.posAtDOM(anchorNode, domSelection.anchorOffset)
              head = view.posAtDOM(focusNode, domSelection.focusOffset)
            } catch { return }
            const max = view.state.doc.content.size
            if (!Number.isInteger(anchor) || !Number.isInteger(head)
              || anchor < 0 || head < 0 || anchor > max || head > max) return
            const selection = TextSelection.between(
              view.state.doc.resolve(anchor),
              view.state.doc.resolve(head),
            )
            if (!selection.eq(view.state.selection)) {
              view.dispatch(view.state.tr
                .setSelection(selection)
                .setMeta('addToHistory', false))
            }
            clearDomSelection(view.dom.ownerDocument)
            // removeAllRanges 会把 DOM 选区落到 <body> 上；重新 dispatch 相同
            // 选区时 ProseMirror 会跳过 DOM 同步（selection 未变化），编辑器
            // 就停留在"PM 有选区、DOM 折叠在 body"的错位状态——WebKit 拒绝
            // 这种输入，表现为选中文字后打字不替换、只响系统警告声。
            // view.focus() 无条件重跑 selectionToDOM（且暂停 DOM 观察器），
            // 把 PM 选区重新写回 DOM，恢复"输入即替换"的语义。
            view.focus()
          }, 0)
        }
        mount.addEventListener('mousedown', handleManagedDragStart, true)
        view.dom.ownerDocument.addEventListener('mousemove', handleManagedDragMove, true)
        view.dom.ownerDocument.addEventListener('mouseup', handleMouseUp, true)
        const onCompositionStart = () => {
          composing = true
          view.dom.ownerDocument.documentElement.classList.add('markleaf-composing')
          clearSelectionHighlight()
        }
        const onCompositionEnd = () => {
          composing = false
          view.dom.ownerDocument.documentElement.classList.remove('markleaf-composing')
          imeHighlightRegistry?.delete(imeHighlightName)
          paintSelectionHighlight()
        }
        // 组字下划线自绘：WebKit 对 marked text 有两种形态——DOM 选区覆盖
        // 组字串时按"选中文字"绘制（无下划线），否则画系统下划线。组字期间
        // 两种形态会随机切换，前端在两种形态下都注册 markleaf-ime 下划线
        // （CSS ::highlight(markleaf-ime)），保证观感恒定为下划线。系统形态
        // 的下划线与自绘线重叠在同一基线位置，视觉上是单线。
        const imeHighlightName = 'markleaf-ime'
        const imeHighlightRegistry = highlightRegistry
        const refreshImeHighlight = () => {
          if (!imeHighlightRegistry) return
          if (!composing) { imeHighlightRegistry.delete(imeHighlightName); return }
          const domSelection = view.dom.ownerDocument.getSelection()
          if (!domSelection || domSelection.rangeCount === 0 || domSelection.isCollapsed
            || !view.dom.contains(domSelection.anchorNode)) {
            imeHighlightRegistry.delete(imeHighlightName)
            return
          }
          try {
            imeHighlightRegistry.set(imeHighlightName,
              new (highlightCtor as any)(domSelection.getRangeAt(0)))
          } catch {
            imeHighlightRegistry.delete(imeHighlightName)
          }
        }
        view.dom.addEventListener('compositionstart', () => { onCompositionStart(); refreshImeHighlight() })
        view.dom.addEventListener('compositionupdate', refreshImeHighlight)
        view.dom.addEventListener('compositionend', () => { onCompositionEnd(); refreshImeHighlight() })
        view.dom.ownerDocument.addEventListener('selectionchange', () => { if (composing) refreshImeHighlight() })
        return {
            destroy() {
              if (managedDragScrollFrame) ownerWindow.cancelAnimationFrame(managedDragScrollFrame)
              managedDragScrollFrame = 0
              managedDragPointer = null
              managedDragScrollRemainder = 0
              managedDragScrollDirection = 0
              mount.removeEventListener('mousedown', handleManagedDragStart, true)
              view.dom.ownerDocument.removeEventListener('mousemove', handleManagedDragMove, true)
              view.dom.ownerDocument.removeEventListener('mouseup', handleMouseUp, true)
              view.dom.removeEventListener('compositionstart', onCompositionStart)
              view.dom.removeEventListener('compositionend', onCompositionEnd)
              view.dom.ownerDocument.removeEventListener('selectionchange', refreshImeHighlight)
              imeHighlightRegistry?.delete(imeHighlightName)
              view.dom.ownerDocument.documentElement.classList.remove('markleaf-composing')
              clearSelectionHighlight()
              highlightRegistry?.delete(selectionHighlightName)
          },
          update(view, previousState) {
            if (previousState.doc !== view.state.doc
              || previousState.selection !== view.state.selection
              || formatPreviewKey.getState(previousState) !== formatPreviewKey.getState(view.state)) {
              paintSelectionHighlight()
            }
          },
        }
      },
        props: {
          decorations(state) {
            // CSS Custom Highlight is O(1) DOM state for a giant selection and
          // avoids wrapping thousands of nodes while the user drags.
          // 只读拖选例外：::highlight 在只读拖动期间不渲染（见
          // readOnlyDragDecoration 注释），放行到下方的 span 包裹路径。
          if (selectionHighlightSupport(typeof window === 'undefined' ? null : window)
            && !readOnlyDragDecoration) {
            return DecorationSet.empty
          }
          if (composing) {
            return DecorationSet.empty
          }
          // Preview shows the actual result, not the selection tint covering it.
          // Keep the logical selection so closing/committing uses the same range.
          if (formatPreviewKey.getState(state)) return DecorationSet.empty
          const { from, to, empty } = state.selection
          if (!(state.selection instanceof TextSelection)
            && !(state.selection instanceof AllSelection)) {
            return DecorationSet.empty
          }
          if (empty || from === to) {
            return DecorationSet.empty
          }
          return DecorationSet.create(state.doc, [
            Decoration.inline(from, to, { class: 'markleaf-themed-selection' }),
          ])
        },
        handleDOMEvents: {
          blur(view) {
            // 原生右键菜单（NSMenu/TrackPopupMenu）弹出时 WebView 会失焦触发
            // blur；此时必须保留选区，否则菜单打开后高亮消失、菜单命令失去
            // 作用范围。前端在 contextmenu 时打 markleafPreserveSelection 标，
            // 菜单关闭随 hideFormatMenu 清除。
            if (view.dom.dataset.markleafPreserveSelection === '1') {
              return false
            }
            // The expanded formula/mermaid source editor lives in document.body
            // and owns the native DOM range while it is open. Blurring the main
            // editor must not collapse its ProseMirror selection or clear the
            // floating editor's text selection after a drag ends.
            if (expandedSourceEditorKey.getState(view.state) !== null) {
              return false
            }
            // 组字期间的瞬时 blur（候选窗、原生菜单、窗口切换）绝不能触发
            // dispatch 或改写 DOM 选区：PM 中途同步选区会让 WebKit 把 marked
            // text 直接提交进文档，候选字随后再落一次——拼音与汉字重复写入
            // 正文。组字的提交/取消完全交给输入法自身。
            if (composing || view.composing) {
              return false
            }
            const selection = view.state.selection
            if (!selection.empty) {
              const collapsed = Selection.near(view.state.doc.resolve(selection.from), 1)
              view.dispatch(
                view.state.tr
                  .setSelection(collapsed)
                  .setMeta('addToHistory', false),
              )
            }
            if (view.dom.ownerDocument.defaultView?.navigator.platform?.includes('Mac')) {
              // WebKit can keep painting its native DOM selection after the
              // themed ProseMirror selection is collapsed. Clear it so formula
              // and other atomic nodes do not retain a stale highlight.
              clearDomSelection(view.dom.ownerDocument)
            }
            return false
          },
        },
      },
    })]
  },
})

// Keep explicit CellSelection state visually stable. Ordinary mouse drags are
// owned by ThemedSelection above and always remain TextSelection; this plugin
// only protects an explicitly-created cell selection from a stale native DOM
// range.
const TableCellSelectionLock = Extension.create({
  name: 'markleafTableCellSelectionLock',
  addProseMirrorPlugins() {
    // Once a table-cell selection owns the visual highlight, WebKit must not
    // be allowed to publish another native text range. This suppression is
    // only for explicit CellSelection, never for ordinary text drags.
    let nativeSelectionSuppressed = false
    let clearingNativeSelection = false
    const unlockCellDrag = (view: Editor['view']): void => {
      view.dom.classList.remove('markleaf-cell-selection-locked')
      nativeSelectionSuppressed = false
    }
    const clearLockedNativeSelection = (view: Editor['view'], settle = false): void => {
      if (!nativeSelectionSuppressed || !(view.state.selection instanceof CellSelection)) return
      clearDomSelection(view.dom.ownerDocument)
      if (!settle) return
      // ProseMirror may have a delayed selectionToDOM pass queued by the
      // original native drag. Clear once after that pass as well, but only
      // once per transition (never on every mousemove).
      window.setTimeout(() => {
        if (nativeSelectionSuppressed && view.state.selection instanceof CellSelection) {
          clearDomSelection(view.dom.ownerDocument)
        }
      }, 0)
      window.setTimeout(() => {
        if (nativeSelectionSuppressed && view.state.selection instanceof CellSelection) {
          clearDomSelection(view.dom.ownerDocument)
        }
      }, 16)
    }

    return [new Plugin({
      view(view) {
        // 统一选区模型：macOS 的普通拖选全部由 ThemedSelection 托管；
        // 本插件只保留显式 CellSelection 的锁定维护与原生选区清洁。

        // Chromium/WebKit 在 user-select:none 内容里持有非折叠原生选区时
        // （右键菜单关闭后焦点恢复，或跨表格拖选管线晚到），会持续重算并
        // 重绘该选区，与 CellSelection 的 decoration 交替形成闪烁。这里必须
        // 同步清理；下一轮定时器会留下一个可见的中间绘制帧。
        const clearStrayNativeSelection = () => {
          if (!nativeSelectionSuppressed) return
          if (!(view.state.selection instanceof CellSelection)) return
          if (clearingNativeSelection) return
          clearingNativeSelection = true
          clearLockedNativeSelection(view)
          clearingNativeSelection = false
        }
        const suppressNativeSelectionStart = (event: Event) => {
          if (!nativeSelectionSuppressed || !(view.state.selection instanceof CellSelection)) return
          event.preventDefault()
          event.stopPropagation()
          clearStrayNativeSelection()
        }
        view.dom.ownerDocument.addEventListener('selectionchange', clearStrayNativeSelection)
        view.dom.ownerDocument.addEventListener('selectstart', suppressNativeSelectionStart, true)

        // 非 macOS 平台：原生引擎驱动拖选，但 PM 的选区同步会把端点钳回
        // 块级原子（分割线等）前的文本末尾并经 selectionToDOM 覆盖原生选
        // 区——高亮表现为"回退到分割线"。在 mousemove 上检测并穿越原子。
        let dragButtonsPressed = false
        const handleAtomCrossing = (event: MouseEvent) => {
          dragButtonsPressed = event.buttons === 1
          if (!dragButtonsPressed) return
          if (nativeSelectionSuppressed) return
          const selection = view.state.selection
          if (!(selection instanceof TextSelection) || selection.empty) return

          const skipBlockAtoms = (from: number): number => {
            let pos = from
            for (let guard = 0; guard < 32; guard++) {
              const $pos = view.state.doc.resolve(pos)
              const after = $pos.nodeAfter
              if (!after || !after.isAtom || !after.isBlock) break
              pos += after.nodeSize
            }
            return pos
          }
          const skipBlockAtomsBackward = (from: number): number => {
            let pos = from
            for (let guard = 0; guard < 32; guard++) {
              const $pos = view.state.doc.resolve(pos)
              const before = $pos.nodeBefore
              if (!before || !before.isAtom || !before.isBlock) break
              pos -= before.nodeSize
            }
            return pos
          }

          const forward = event.movementY >= 0
          const newFrom = forward ? selection.from : skipBlockAtomsBackward(selection.from)
          const newTo = forward ? skipBlockAtoms(selection.to) : selection.to
          if (newFrom === selection.from && newTo === selection.to) return

          try {
            const extended = TextSelection.between(
              view.state.doc.resolve(newFrom),
              view.state.doc.resolve(newTo),
            )
            if (!extended.eq(selection) && !extended.empty) {
              view.dispatch(view.state.tr
                .setSelection(extended)
                .setMeta('addToHistory', false))
            }
          } catch {
            // 边界间的瞬时端点不需要处理；下一帧会重新检测。
          }
        }
        view.dom.ownerDocument.addEventListener('mousemove', handleAtomCrossing, true)

        const onKeyDown = (event: KeyboardEvent) => {
          if (event.key !== 'Shift') unlockCellDrag(view)
        }
        view.dom.ownerDocument.addEventListener('keydown', onKeyDown, true)

        return {
          update(updatedView: Editor['view'], prevState: Editor['state']) {
            // 跟随选区类型：CellSelection 出现/消失时自动锁定/解锁，
            // 无论其来源（tableEditing 拖选、程序化构造、恢复等）。
            const isCell = updatedView.state.selection instanceof CellSelection
            const wasCell = prevState.selection instanceof CellSelection
            if (isCell === wasCell) return
            if (isCell) {
              nativeSelectionSuppressed = true
              updatedView.dom.classList.add('markleaf-cell-selection-locked')
              // 清原生选区延迟到下一帧：同步清会触发 selectionchange →
              // PM 的选区观察器 → 派发折叠交易 → 与刚设的 CellSelection
              // 竞争（jsdom 测试中会在同一同步周期内搅掉锁定状态）。
              window.setTimeout(() => {
                if (nativeSelectionSuppressed && updatedView.state.selection instanceof CellSelection) {
                  clearLockedNativeSelection(updatedView, true)
                }
              }, 0)
            } else {
              unlockCellDrag(updatedView)
            }
          },
          destroy() {
            view.dom.ownerDocument.removeEventListener('keydown', onKeyDown, true)
            view.dom.ownerDocument.removeEventListener('selectionchange', clearStrayNativeSelection)
            view.dom.ownerDocument.removeEventListener('selectstart', suppressNativeSelectionStart, true)
            view.dom.ownerDocument.removeEventListener('mousemove', handleAtomCrossing, true)
          },
        }
      },
})]
  },
})

/// Esc 折叠可视化编辑器选区（供 main.ts 的全局 keydown 调用）。
export function collapseVisualSelection(editor: Editor): boolean {
  const selection = editor.state.selection
  if (selection.empty) {
    return false
  }
  editor.commands.setTextSelection(selection.from)
  return true
}

/// 段落左侧浮动操作按钮的状态：按钮本体由宿主入口作为 overlay 渲染，
/// 这里仅保留当前高亮块的 ProseMirror 状态，避免 contenteditable 内部插入 widget 干扰 IME。
const blockHandleKey = new PluginKey('markleaf-block-handle')

export type BlockHandleRequest = { clientX: number; clientY: number; position: number }
export type BlockHandleInfo = { position: number; label: string; viewportTop: number; active: boolean }

type BlockHandleState = { activeBlock: number | null }
type BlockHandleMeta = Partial<BlockHandleState>
let blockHandleVisible = true
let blockHandleComposing = false

let blockTypeLabels: Record<string, string> = {}

export function setBlockTypeLabels(labels: Record<string, string>): void {
  blockTypeLabels = labels
}

function getBlockTypeLabel(state: Editor['state'], from: number): string {
  const $from = state.doc.resolve(from)
  // 表格优先：只要位于表格内，无论内部是段落还是标题，都显示“表”。
  for (let depth = 1; depth <= $from.depth; depth += 1) {
    if ($from.node(depth).type.name === 'table') {
      return blockTypeLabels.blockTable ?? '表'
    }
  }
  for (let depth = $from.depth; depth >= 1; depth -= 1) {
    const node = $from.node(depth)
    const name = node.type.name
    if (isFootnoteDefinitionBlock(node)) return blockTypeLabels.blockFootnote ?? '注'
    if (name === 'heading') return blockTypeLabels[`blockHeading${node.attrs.level}`] ?? 'H'
    if (name === 'bulletList') return blockTypeLabels.blockBulletList ?? '•'
    if (name === 'orderedList') return blockTypeLabels.blockOrderedList ?? '1.'
    if (name === 'taskList') return blockTypeLabels.blockTaskList ?? '☑'
    if (name === 'blockquote') return blockTypeLabels.blockBlockquote ?? '❝'
    if (name === 'alert') return blockTypeLabels.blockAlert ?? '示'
    if (name === 'codeBlock') return blockTypeLabels.blockCodeBlock ?? '</>'
    if (name === 'mermaid') return blockTypeLabels.blockMermaid ?? '⧉'
  }
  return blockTypeLabels.blockParagraph ?? '¶'
}

function isFootnoteDefinitionBlock(node: { type: { name: string }; textContent: string }): boolean {
  return node.type.name === 'paragraph' && parseFootnoteDefinitionText(node.textContent) !== null
}

function parseFootnoteDefinitionText(text: string): FootnoteDefinition | null {
  const match = new RegExp(`^\\s*${FOOTNOTE_DEFINITION_SENTINEL}?\\[\\^([^\\]\\n]+)\\]:[ \\t]*(.*)$`, 's').exec(text)
  if (!match) return null
  return {
    label: match[1]!.trim(),
    body: match[2] ?? '',
  }
}

export function getFootnoteLabels(editor: Editor): string[] {
  const labels = new Set<string>()
  editor.state.doc.descendants(node => {
    if (node.type.name === 'footnoteReference') labels.add(String(node.attrs.label))
    if (node.isTextblock) {
      const definition = parseFootnoteDefinitionText(node.textContent)
      if (definition) labels.add(definition.label)
    }
  })
  return [...labels]
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}



function getNodeText(node: any): string {
  if (typeof node?.textContent === 'string') return node.textContent
  if (typeof node?.text === 'string') return node.text
  const content = Array.isArray(node?.content) ? node.content : []
  return content.map(getNodeText).join('')
}

function inlineContentAfterTextOffset(content: any[], offset: number): any[] {
  const result: any[] = []
  let remaining = Math.max(0, offset)

  for (const child of content) {
    const text = getNodeText(child)
    if (remaining >= text.length) {
      remaining -= text.length
      continue
    }

    if (remaining > 0 && typeof child?.text === 'string') {
      result.push({ ...child, text: child.text.slice(remaining) })
      remaining = 0
      continue
    }

    result.push(child)
    remaining = 0
  }

  return result
}

function getCurrentBlockPositionFromState(state: Editor['state']): number | null {
  const { from } = state.selection
  const $from = state.doc.resolve(from)
  let insideList = false
  for (let depth = $from.depth; depth >= 1; depth -= 1) {
    if (['bulletList', 'orderedList', 'taskList'].includes($from.node(depth).type.name)) {
      insideList = true
      break
    }
  }

  let nodePos = $from.before($from.depth)
  if (insideList) {
    for (let depth = $from.depth; depth >= 1; depth -= 1) {
      const name = $from.node(depth).type.name
      if (name === 'listItem' || name === 'taskItem') {
        nodePos = $from.before(depth)
        break
      }
    }
  }
  return nodePos
}

export function getCurrentBlockPosition(editor: Editor): number | null {
  return getCurrentBlockPositionFromState(editor.state)
}

export function getBlockHandleInfo(editor: Editor): BlockHandleInfo | null {
  if (!blockHandleVisible || blockHandleComposing) return null
  const state = editor.state
  const { from, empty } = state.selection
  const $from = state.doc.resolve(from)
  const parentName = $from.parent.type.name
  let insideList = false
  for (let depth = $from.depth; depth >= 1; depth -= 1) {
    if (['bulletList', 'orderedList', 'taskList'].includes($from.node(depth).type.name)) {
      insideList = true
      break
    }
  }
  if (!empty || (parentName !== 'paragraph' && parentName !== 'heading' && parentName !== 'codeBlock' && parentName !== 'mermaid' && parentName !== 'alert')) {
    return null
  }

  const nodePos = getCurrentBlockPosition(editor)
  if (nodePos === null) return null
  let coordsPos = $from.start()
  if (insideList) {
    for (let depth = $from.depth; depth >= 1; depth -= 1) {
      const name = $from.node(depth).type.name
      if (name === 'listItem' || name === 'taskItem') {
        coordsPos = nodePos + 1
        break
      }
    }
  }

  try {
    const nodeDom = editor.view.nodeDOM(nodePos)
    const rect = nodeDom instanceof Element ? nodeDom.getBoundingClientRect() : editor.view.coordsAtPos(coordsPos)
    const { activeBlock } = blockHandleKey.getState(state) ?? { activeBlock: null }
    return {
      position: nodePos,
      label: getBlockTypeLabel(state, from),
      viewportTop: rect.top,
      active: activeBlock === nodePos,
    }
  } catch {
    return null
  }
}

const BlockHandle = Extension.create({
  name: 'markleafBlockHandle',
  addProseMirrorPlugins() {
    return [new Plugin({
      key: blockHandleKey,
      state: {
        init: (): BlockHandleState => ({ activeBlock: null }),
        apply(transaction, previous): BlockHandleState {
          const update = transaction.getMeta(blockHandleKey) as BlockHandleMeta | undefined
          if (update) return { ...previous, ...update }
          if (transaction.docChanged) return { activeBlock: null }
          return previous
        },
      },
      appendTransaction(transactions, _oldState, newState) {
        if (blockHandleComposing) return null
        // 光标移出高亮段落时，自动清除段落背景高亮。
        if (!transactions.some((tr) => tr.selectionSet)) return null
        const { activeBlock } = blockHandleKey.getState(newState) ?? { activeBlock: null }
        if (activeBlock === null) return null
        // Any document edit invalidates the transient block selection. This
        // covers Enter/split transactions and Android IME paths that do not
        // emit a DOM keydown before the new paragraph is committed.
        if (transactions.some((tr) => tr.docChanged)) {
          return newState.tr.setMeta(blockHandleKey, { activeBlock: null } satisfies BlockHandleMeta)
        }
        const node = newState.doc.nodeAt(activeBlock)
        if (!node) return null
        const blockEnd = activeBlock + node.nodeSize
        const { from, to } = newState.selection
        if (from >= activeBlock && to <= blockEnd) return null
        return newState.tr.setMeta(blockHandleKey, { activeBlock: null } satisfies BlockHandleMeta)
      },
      props: {
        handleDOMEvents: {
          compositionstart() {
            // 仅记录标志，不在此处 dispatch：立即 dispatch 会干扰 IME 组合输入的 DOM 同步，
            // 导致首个拼音字符被额外保留。手柄会在后续正常输入事务刷新 decoration 时自然隐藏。
            blockHandleComposing = true
            return false
          },
          compositionend(view) {
            window.setTimeout(() => {
              blockHandleComposing = false
              if (!view.isDestroyed) {
                view.dispatch(view.state.tr.setMeta(blockHandleKey, {} satisfies BlockHandleMeta))
              }
            }, 50)
            return false
          },
        },
        decorations(state) {
          const { activeBlock } = blockHandleKey.getState(state) ?? { activeBlock: null }
          const decorations: Decoration[] = []
          if (activeBlock !== null) {
            const node = state.doc.nodeAt(activeBlock)
            if (node) decorations.push(Decoration.node(
              activeBlock,
              activeBlock + node.nodeSize,
              { class: 'markleaf-block-active' },
            ))
          }
          return decorations.length > 0
            ? DecorationSet.create(state.doc, decorations)
            : DecorationSet.empty
        },
      },
    })]
  },
})

// MarkText's focus mode is model-driven: the editor root enables the mode and
// the editor marks the active block from its selection state. ProseMirror's
// node decorations provide the same contract without depending on the native
// DOM selection having been synchronized yet.
const EditorFocusMode = Extension.create({
  name: 'markleafEditorFocusMode',
  addProseMirrorPlugins() {
    return [new Plugin({
      key: editorFocusModeKey,
      state: {
        init: () => false,
        apply(transaction, previous) {
          const enabled = transaction.getMeta(editorFocusModeKey)
          return typeof enabled === 'boolean' ? enabled : previous
        },
      },
      props: {
        decorations(state) {
          if (!editorFocusModeKey.getState(state)) return DecorationSet.empty

          const $from = state.doc.resolve(state.selection.from)
          const currentTopLevelPosition = $from.depth > 0 ? $from.before(1) : null
          const decorations: Decoration[] = []
          state.doc.forEach((node, position) => {
            decorations.push(Decoration.node(
              position,
              position + node.nodeSize,
              {
                class: position === currentTopLevelPosition
                  ? 'markleaf-focus-line'
                  : 'markleaf-focus-dim',
              },
            ))
          })
          return decorations.length > 0 ? DecorationSet.create(state.doc, decorations) : DecorationSet.empty
        },
      },
    })]
  },
})

export function setEditorFocusMode(editor: Editor, enabled: boolean): void {
  if (editorFocusModeKey.getState(editor.state) === enabled) return
  editor.view.dispatch(editor.state.tr.setMeta(editorFocusModeKey, enabled).setMeta('skipTrailingNode', true))
}

export function setBlockHighlight(editor: Editor, position: number | null): void {
  editor.view.dispatch(editor.state.tr.setMeta(blockHandleKey, { activeBlock: position } satisfies BlockHandleMeta).setMeta('skipTrailingNode', true))
}

export function setBlockHandleVisible(editor: Editor, visible: boolean): void {
  if (blockHandleVisible === visible) return
  blockHandleVisible = visible
  editor.view.dispatch(editor.state.tr.setMeta(blockHandleKey, {} satisfies BlockHandleMeta).setMeta('skipTrailingNode', true))
}

function decodeImageCaption(value: string | undefined): string | null {
  if (!value) return null
  try { return decodeURIComponent(value) } catch { return value }
}

function parseImageMetadata(title: unknown): ImageMetadata {
  const empty: ImageMetadata = {
    title: null, width: null, height: null, widthPercent: null, aspectRatio: null, rotation: 0, caption: null,
  }
  if (typeof title !== 'string') {
    return empty
  }

  const percentMatch = imagePercentPattern.exec(title)
  if (percentMatch) {
    const metadataStart = percentMatch.index + (percentMatch[0].startsWith(imageMetadataSeparator) ? imageMetadataSeparator.length : 0)
    const ordinaryTitle = title.slice(0, percentMatch.index).trimEnd()
    return {
      title: metadataStart === 0 ? null : ordinaryTitle || null,
      width: null,
      height: null,
      widthPercent: Number(percentMatch[1]),
      aspectRatio: Number(percentMatch[2]),
      rotation: Number(percentMatch[3]) as ImageMetadata['rotation'],
      caption: decodeImageCaption(percentMatch[4]),
    }
  }

  const match = imageMetadataPattern.exec(title)
  if (!match) {
    const captionMatch = imageCaptionOnlyPattern.exec(title)
    if (captionMatch) {
      const captionStart = captionMatch.index + (captionMatch[0].startsWith(imageMetadataSeparator) ? imageMetadataSeparator.length : 0)
      const ordinaryCaptionTitle = title.slice(0, captionMatch.index).trimEnd()
      return {
        ...empty,
        title: captionStart === 0 ? null : ordinaryCaptionTitle || null,
        caption: decodeImageCaption(captionMatch[1]),
      }
    }
    return { ...empty, title }
  }

  const metadataStart = match.index + (match[0].startsWith(imageMetadataSeparator) ? imageMetadataSeparator.length : 0)
  const ordinaryTitle = title.slice(0, match.index).trimEnd()
  return {
    title: metadataStart === 0 ? null : ordinaryTitle || null,
    width: Number(match[1]),
    height: Number(match[2]),
    widthPercent: null,
    aspectRatio: null,
    rotation: Number(match[3]) as ImageMetadata['rotation'],
    caption: decodeImageCaption(match[4]),
  }
}

function serializeImageTitle(attrs: Record<string, unknown>): string | null {
  const title = typeof attrs.title === 'string' && attrs.title.length > 0 ? attrs.title : null
  const caption = typeof attrs.caption === 'string' && attrs.caption.length > 0 ? attrs.caption : null
  const captionSuffix = caption ? `;caption=${encodeURIComponent(caption)}` : ''
  const widthPercent = typeof attrs.widthPercent === 'number' && Number.isFinite(attrs.widthPercent)
    ? Math.round(attrs.widthPercent)
    : null
  const aspectRatio = typeof attrs.aspectRatio === 'number' && Number.isFinite(attrs.aspectRatio)
    ? attrs.aspectRatio
    : null
  const rotation = normalizeImageRotation(attrs.rotation)

  if (widthPercent !== null && aspectRatio !== null) {
    const metadata = `${imageMetadataPrefix}widthPct=${widthPercent};ratio=${aspectRatio.toFixed(4)};rotation=${rotation}${captionSuffix}`
    return title ? `${title}${imageMetadataSeparator}${metadata}` : metadata
  }

  const width = typeof attrs.width === 'number' && Number.isFinite(attrs.width) ? Math.round(attrs.width) : null
  const height = typeof attrs.height === 'number' && Number.isFinite(attrs.height) ? Math.round(attrs.height) : null

  if (width !== null && height !== null) {
    const metadata = `${imageMetadataPrefix}width=${width};height=${height};rotation=${rotation}${captionSuffix}`
    return title ? `${title}${imageMetadataSeparator}${metadata}` : metadata
  }

  if (caption) {
    const metadata = `${imageMetadataPrefix}caption=${encodeURIComponent(caption)}`
    return title ? `${title}${imageMetadataSeparator}${metadata}` : metadata
  }

  return title
}

function normalizeImageRotation(value: unknown): ImageMetadata['rotation'] {
  return value === 90 || value === 180 || value === 270 ? value : 0
}

function parseNullableNumber(value: string | null): number | null {
  if (value === null) return null
  const parsed = Number(value)
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null
}

function escapeMarkdownImageText(value: unknown): string {
  return typeof value === 'string' ? value.replace(/([\\\[\]])/g, '\\$1') : ''
}

function escapeMarkdownImageTitle(value: string): string {
  return value.replace(/([\\"])/g, '\\$1')
}

/// 动态获取当前正文内容区宽度（.markleaf-document），而非固定的最大宽度，
/// 使图片百分比在窗口缩放时随内容区宽度实时变化。
function getPageWidth(): number {
  const doc = document.querySelector<HTMLElement>('.markleaf-document')
  if (doc) {
    const rect = doc.getBoundingClientRect()
    if (rect.width > 0) return rect.width
  }
  return parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--ml-max-width')) || 820
}

type SelectedImageNode = {
  type: { name: string }
  attrs: Record<string, unknown>
}

function getSelectedImage(editor: Editor): SelectedImageNode | null {
  const selection = editor.state.selection
  if (!('node' in selection)) {
    return null
  }
  const node = selection.node as SelectedImageNode
  return node.type.name === 'image' ? node : null
}

function getSelectedMathMode(editor: Editor): 'inline' | 'block' | null {
  const selection = editor.state.selection
  if (!('node' in selection)) {
    return null
  }
  const node = selection.node as SelectedImageNode
  if (node.type.name === 'mathInline') return 'inline'
  if (node.type.name === 'mathBlock') return 'block'
  return null
}

function getSelectionScope(editor: Editor): NonNullable<EditorCommandState['selectionScope']> {
  const { selection } = editor.state
  if (selection instanceof CellSelection) return 'cells'
  if (selection instanceof NodeSelection) return 'singleObject'
  if (selection.empty) return 'caret'
  const boundary = ($pos: typeof selection.$from): number | null => {
    for (let depth = $pos.depth; depth > 0; depth--) {
      if (['table', 'codeBlock', 'frontMatter', 'mathBlock', 'mermaid'].includes($pos.node(depth).type.name)) return $pos.before(depth)
    }
    return null
  }
  const from = boundary(selection.$from)
  const to = boundary(selection.$to)
  if (from !== to) return 'mixed'
  if (from !== null) return 'text'
  let containsObject = false
  editor.state.doc.nodesBetween(selection.from, selection.to, node => {
    if (['table', 'codeBlock', 'frontMatter', 'mathBlock', 'mermaid'].includes(node.type.name)) containsObject = true
  })
  return containsObject ? 'mixed' : 'text'
}

function getTableOperationRect(editor: Editor): ReturnType<typeof selectedRect> | null {
  if (getSelectionScope(editor) === 'mixed' || !editor.isActive('table')) return null
  try {
    const rect = selectedRect(editor.state)
    return rect
  } catch { return null }
}

function normalizeTableHeader(tr: Transaction): boolean {
  const { $from } = tr.selection
  for (let depth = $from.depth; depth > 0; depth--) {
    const table = $from.node(depth)
    if (table.type.name !== 'table') continue
    const header = tr.doc.type.schema.nodes.tableHeader
    if (!header || !table.firstChild) return true
    const start = $from.start(depth)
    table.firstChild.forEach((cell, offset) => {
      if (cell.type !== header) tr.setNodeMarkup(start + 1 + offset, header, cell.attrs)
    })
    break
  }
  return true
}

function alignTableColumn(editor: Editor, alignment: 'left' | 'center' | 'right'): boolean {
  const rect = getTableOperationRect(editor)
  if (!rect) return false
  const { $from } = editor.state.selection
  let tableDepth = -1
  let cellDepth = -1

  for (let depth = $from.depth; depth > 0; depth -= 1) {
    const name = $from.node(depth).type.name
    if (cellDepth < 0 && (name === 'tableCell' || name === 'tableHeader')) cellDepth = depth
    if (name === 'table') {
      tableDepth = depth
      break
    }
  }
  if (tableDepth < 0 || cellDepth < 1) return false

  const table = $from.node(tableDepth)
  // TableMap positions are relative to the table content start, not the
  // table node's opening position.
  const tablePosition = $from.start(tableDepth)
  const cellPosition = $from.before(cellDepth)
  const relativeCellPosition = cellPosition - tablePosition
  const map = TableMap.get(table)
  const cellIndex = map.map.indexOf(relativeCellPosition)
  if (cellIndex < 0) return false

  const columns = new Set(Array.from({ length: rect.right - rect.left }, (_, index) => rect.left + index))
  const transaction = editor.state.tr
  const updatedCellPositions = new Set<number>()

  for (let row = 0; row < map.height; row += 1) for (const column of columns) {
    const position = map.map[row * map.width + column]
    if (position === undefined || updatedCellPositions.has(position)) continue
    const absolutePosition = tablePosition + position
    const cell = transaction.doc.nodeAt(absolutePosition)
    if (!cell || (cell.type.name !== 'tableCell' && cell.type.name !== 'tableHeader')) continue
    transaction.setNodeMarkup(absolutePosition, undefined, { ...cell.attrs, align: alignment })
    updatedCellPositions.add(position)
  }

  if (updatedCellPositions.size === 0) return false
  editor.view.dispatch(transaction)
  return true
}

const MarkLeafImage = Image.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      src: {
        default: null,
        parseHTML: element => getMarkLeafImagePath(element) ?? element.getAttribute('src'),
        renderHTML: attributes => ({
          src: attributes.src,
        }),
      },
      rotation: {
        default: 0,
        parseHTML: element => normalizeImageRotation(Number(element.getAttribute('data-markleaf-rotation'))),
        renderHTML: attributes => ({
          'data-markleaf-rotation': normalizeImageRotation(attributes.rotation),
        }),
      },
      widthPercent: {
        default: null,
        parseHTML: element => parseNullableNumber(element.getAttribute('data-markleaf-width-percent')),
        renderHTML: attributes => ({
          'data-markleaf-width-percent': attributes.widthPercent ?? null,
        }),
      },
      aspectRatio: {
        default: null,
        parseHTML: element => parseNullableNumber(element.getAttribute('data-markleaf-aspect-ratio')),
        renderHTML: attributes => ({
          'data-markleaf-aspect-ratio': attributes.aspectRatio ?? null,
        }),
      },
      caption: {
        default: null,
        parseHTML: element => element.getAttribute('data-markleaf-caption'),
        renderHTML: attributes => ({
          'data-markleaf-caption': attributes.caption ?? null,
        }),
      },
    }
  },

  renderHTML({ node, HTMLAttributes }) {
    const attrs = node.attrs as Record<string, unknown>
    const markdownPath = typeof HTMLAttributes.src === 'string' ? HTMLAttributes.src : ''
    const widthPercent = typeof attrs.widthPercent === 'number' ? attrs.widthPercent : null
    const aspectRatio = typeof attrs.aspectRatio === 'number' ? attrs.aspectRatio : null
    const rotation = normalizeImageRotation(attrs.rotation)

    let width = typeof attrs.width === 'number' ? attrs.width : null
    let height = typeof attrs.height === 'number' ? attrs.height : null

    // 导出/复制 HTML 没有 NodeView，需在此把百分比尺寸换算成像素，
    // 否则图片会按原始尺寸渲染（导出 PDF 时图片巨大）。
    if (width === null && height === null && widthPercent !== null && aspectRatio !== null) {
      width = Math.round(getPageWidth() * widthPercent / 100)
      height = Math.round(width * aspectRatio)
    }

    const styles: string[] = ['display:block', 'margin:0.85em auto', 'max-width:100%']
    if (width !== null && height !== null) {
      const displayWidth = rotation === 90 || rotation === 270 ? height : width
      const displayHeight = rotation === 90 || rotation === 270 ? width : height
      // 用 aspect-ratio 代替固定高度：max-width 收缩时高度同步缩放，保持原始比例不变。
      styles.push(`width:${displayWidth}px`, `aspect-ratio:${displayWidth} / ${displayHeight}`)
    }
    if (rotation !== 0) {
      styles.push(`transform:rotate(${rotation}deg)`)
    }

    const caption = typeof attrs.caption === 'string' && attrs.caption.length > 0 ? attrs.caption : null
    const img = ['img', {
      ...HTMLAttributes,
      src: resolveImageResource(markdownPath),
      'data-markleaf-path': markdownPath,
      style: styles.join(';'),
    }] as [string, Record<string, any>]

    if (caption) {
      return ['figure', { class: 'markleaf-figure' }, img, ['figcaption', { class: 'markleaf-figcaption' }, caption]]
    }

    return img
  },

  parseMarkdown(token, helpers) {
    const metadata = parseImageMetadata(token.title)
    return helpers.createNode('image', {
      src: token.href,
      alt: token.text,
      title: metadata.title,
      width: metadata.width,
      height: metadata.height,
      widthPercent: metadata.widthPercent,
      aspectRatio: metadata.aspectRatio,
      rotation: metadata.rotation,
      caption: metadata.caption,
    })
  },

  renderMarkdown(node) {
    const src = node.attrs?.src ?? ''
    const alt = escapeMarkdownImageText(node.attrs?.alt)
    const title = serializeImageTitle(node.attrs ?? {})
    return title
      ? `![${alt}](${src} "${escapeMarkdownImageTitle(title)}")`
      : `![${alt}](${src})`
  },

  addNodeView() {
    return ({ node, getPos, editor }) => {
      const frame = document.createElement('div')
      frame.className = 'markleaf-image-frame'
      const image = document.createElement('img')
      image.className = 'markleaf-image-content'
      image.draggable = false
      frame.appendChild(image)

      const applyImageLayout = (attrs: Record<string, unknown>, previewWidth?: number, previewHeight?: number) => {
        const widthPercent = typeof attrs.widthPercent === 'number' ? attrs.widthPercent : null
        const aspectRatio = typeof attrs.aspectRatio === 'number' ? attrs.aspectRatio : null
        let width = previewWidth ?? (typeof attrs.width === 'number' ? attrs.width : null)
        let height = previewHeight ?? (typeof attrs.height === 'number' ? attrs.height : null)

        if (previewWidth === undefined && previewHeight === undefined && widthPercent !== null && aspectRatio !== null) {
          const pageWidth = getPageWidth()
          width = Math.round(pageWidth * widthPercent / 100)
          height = Math.round(width * aspectRatio)
        }

        const rotation = normalizeImageRotation(attrs.rotation)
        const hasExplicitSize = width !== null && height !== null

        frame.dataset.markleafRotation = String(rotation)
        if (hasExplicitSize) {
          frame.style.width = `${width}px`
          frame.style.height = `${height}px`
          image.style.position = 'absolute'
          image.style.left = '50%'
          image.style.top = '50%'
          image.style.width = `${rotation === 90 || rotation === 270 ? height : width}px`
          image.style.height = `${rotation === 90 || rotation === 270 ? width : height}px`
          // 旋转后内容尺寸可能大于 frame，禁用 max-width:100%，避免被压缩导致上下留白。
          image.style.maxWidth = 'none'
          image.style.transform = `translate(-50%, -50%) rotate(${rotation}deg)`
        } else {
          frame.style.removeProperty('width')
          frame.style.removeProperty('height')
          image.style.position = 'static'
          image.style.removeProperty('left')
          image.style.removeProperty('top')
          image.style.width = 'auto'
          image.style.height = 'auto'
          image.style.removeProperty('max-width')
          image.style.transform = rotation === 0 ? 'none' : `rotate(${rotation}deg)`
        }
      }

      const syncImage = (attrs: Record<string, unknown>) => {
        const markdownPath = typeof attrs.src === 'string' ? attrs.src : ''
        image.src = resolveImageResource(markdownPath, image)
        image.setAttribute('data-markleaf-path', markdownPath)
        image.setAttribute('data-markleaf-rotation', String(normalizeImageRotation(attrs.rotation)))
        if (typeof attrs.alt === 'string') image.alt = attrs.alt
        else image.removeAttribute('alt')
        if (typeof attrs.title === 'string') image.title = attrs.title
        else image.removeAttribute('title')
        applyImageLayout(attrs)
      }

      const updateNaturalAspectRatio = () => {
        const naturalWidth = image.naturalWidth
        const naturalHeight = image.naturalHeight
        if (!Number.isFinite(naturalWidth) || !Number.isFinite(naturalHeight)
          || naturalWidth <= 0 || naturalHeight <= 0) return
        const position = getPos()
        const attrs = currentNode.attrs as Record<string, unknown>
        if (position === undefined || typeof attrs.widthPercent !== 'number') return
        const aspectRatio = naturalHeight / naturalWidth
        if (attrs.aspectRatio === aspectRatio && attrs.width == null && attrs.height == null) return
        editor.view.dispatch(editor.state.tr.setNodeMarkup(position, undefined, {
          ...attrs,
          aspectRatio,
          width: null,
          height: null,
        }))
      }
      image.addEventListener('load', updateNaturalAspectRatio)

      let currentNode = node
      const nodeView = new ResizableNodeView({
        element: frame,
        editor,
        node,
        getPos,
        onResize: (width, height) => applyImageLayout(currentNode.attrs, width, height),
        onCommit: (width, height) => {
          const position = getPos()
          if (position === undefined) return
          const pageWidth = getPageWidth()
          const widthPercent = Math.round(width / pageWidth * 100)
          const aspectRatio = height / width
          editor.view.dispatch(editor.state.tr.setNodeMarkup(position, undefined, {
            ...currentNode.attrs,
            widthPercent,
            aspectRatio,
            width: null,
            height: null,
          }))
          editor.commands.setNodeSelection(position)
        },
        onUpdate: updatedNode => {
          if (updatedNode.type !== currentNode.type) return false
          currentNode = updatedNode
          syncImage(updatedNode.attrs)
          return true
        },
        options: {
          directions: ['top-left', 'top-right', 'bottom-left', 'bottom-right'],
          min: { width: 48, height: 48 },
          preserveAspectRatio: true,
          className: {
            container: 'markleaf-image-node',
            wrapper: 'markleaf-image-resize-wrapper',
            handle: 'markleaf-image-resize-handle',
            resizing: 'is-resizing',
          },
        },
      })

      syncImage(node.attrs)

      // 监听窗口/编辑器尺寸变化，实时重算百分比尺寸的图片布局。
      // 观察 #editor（随窗口宽度连续变化），而非 max-width 封顶的 .markleaf-document。
      const container = document.getElementById('editor') ?? document.body
      let observer: ResizeObserver | null = null
      if (container) {
        observer = new ResizeObserver(() => {
          // ResizableNodeView writes preview dimensions directly while a handle is
          // being dragged. Reapplying the persisted percentage here would fight
          // that preview and make the handle jump between old and new positions.
          if (nodeView.dom.dataset.resizeState === 'true') return
          if (typeof currentNode.attrs.widthPercent === 'number') {
            applyImageLayout(currentNode.attrs)
          }
        })
        observer.observe(container)
      }

      const originalDestroy = nodeView.destroy?.bind(nodeView)
      nodeView.destroy = () => {
        observer?.disconnect()
        image.removeEventListener('load', updateNaturalAspectRatio)
        originalDestroy?.()
      }

      return nodeView
    }
  },
})

const MarkLeafTable = Table.extend({
  name: 'table',
  addNodeView() { return ({ node, view, getPos }) => createTableLayoutView(node, view, getPos) },
  parseMarkdown: parseLayoutTable,
  addAttributes() {
    return {
      ...this.parent?.(),
      ...tableLayoutAttributes,
      caption: {
        default: null,
        parseHTML: (element: HTMLElement) => element.getAttribute('data-markleaf-caption'),
        renderHTML: (attributes: Record<string, unknown>) => ({
          'data-markleaf-caption': attributes.caption ?? null,
        }),
      },
    }
  },
  renderHTML(props: any) {
    if (!parseTableLayout(props.node?.attrs?.tableLayout, tableShape(props.node))) {
      props = { ...props, HTMLAttributes: { ...props.HTMLAttributes } }
      delete props.HTMLAttributes[TABLE_LAYOUT_ATTRIBUTE]
    }
    const table = (this as any).parent?.(props)
    const caption = typeof props.node?.attrs?.caption === 'string' && props.node.attrs.caption.length > 0 ? props.node.attrs.caption : null
    if (!caption) return table
    return ['figure', { class: 'markleaf-figure' }, ['figcaption', { class: 'markleaf-figcaption' }, caption], table]
  },
  renderMarkdown(node: any, helpers: any) {
    const markdown = renderTableToMarkdown(node, helpers)
    const caption = typeof node.attrs?.caption === 'string' && node.attrs.caption.length > 0 ? node.attrs.caption : null
    const withLayout = tableLayoutMarkdownPrefix(node) + markdown
    return caption ? `> tablecaption: ${caption}\n\n${withLayout}` : withLayout
  },
  markdownTokenizer: layoutTableTokenizer,
})

// 加载文档后，把「> tablecaption: …」引用块合并为紧跟其后的表格的 caption 属性。
// 用 addToHistory:false 避免污染撤销历史。
function normalizeTableCaptions(editor: Editor): void {
  const { doc } = editor.state
  const tr = editor.state.tr
  let changed = false
  // 从后往前处理：删除引用块只会使其后方位置左移，倒序可保证后续（更靠前）标题的坐标不受影响。
  for (let i = doc.childCount - 1; i >= 0; i--) {
    const node = doc.child(i)
    if (node.type.name !== 'blockquote' || !node.textContent.startsWith('tablecaption:')) {
      continue
    }
    const next = doc.child(i + 1)
    if (next?.type.name !== 'table') {
      continue
    }
    let blockquotePos = 0
    for (let j = 0; j < i; j++) {
      blockquotePos += doc.child(j).nodeSize
    }
    // 把引用块段落序列化回 Markdown，再剥离前缀，保留粗体/斜体等行内格式。
    const paragraph = node.firstChild
    const markdown = paragraph
      ? ((editor as any).markdown?.serialize?.(paragraph.content.toJSON()) ?? '')
      : ''
    const caption = markdown.slice('tablecaption: '.length).trim()
    const tablePos = blockquotePos + node.nodeSize
    tr.setNodeMarkup(tablePos, undefined, { ...next.attrs, caption: caption || null })
    tr.delete(blockquotePos, tablePos)
    changed = true
  }
  if (changed) {
    editor.view.dispatch(tr.setMeta('addToHistory', false))
  }
}

function escapeCaptionHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

function applyCaptionMarks(escaped: string): string {
  return escaped
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/~~([^~]+)~~/g, '<del>$1</del>')
    .replace(/(^|[^*])\*([^*]+)\*(?!\*)/g, '$1<em>$2</em>')
}

function renderCaptionHtml(caption: string): string {
  return applyCaptionMarks(escapeCaptionHtml(caption))
}

// 供导出后处理使用：getHTML() 已转义 HTML，这里只套用行内 Markdown。
export function renderEscapedCaptionHtml(escapedCaption: string): string {
  return applyCaptionMarks(escapedCaption)
}

function createCaptionElement(caption: string, kind: 'table' | 'image'): HTMLDivElement {
  const el = document.createElement('div')
  el.className = `markleaf-caption markleaf-caption-${kind}`
  el.contentEditable = 'false'
  el.innerHTML = renderCaptionHtml(caption)
  return el
}

const FootnoteReference = Node.create({
  name: 'footnoteReference',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: false,

  addAttributes() {
    return {
      label: {
        default: '',
        parseHTML: (element: HTMLElement) => element.getAttribute('data-footnote-ref') ?? '',
        renderHTML: (attributes: Record<string, unknown>) => ({
          'data-footnote-ref': attributes.label ?? '',
        }),
      },
    }
  },

  parseHTML() {
    return [{ tag: 'sup[data-footnote-ref]' }]
  },

  renderHTML({ node }) {
    const label = typeof node.attrs.label === 'string' ? node.attrs.label : ''
    return ['sup', { 'data-footnote-ref': label, class: 'markleaf-footnote-ref' }, `[${label}]`]
  },

  renderMarkdown(node) {
    const label = typeof node.attrs?.label === 'string' ? node.attrs.label : ''
    return `[^${label}]`
  },

  parseMarkdown(token, helpers) {
    return helpers.createNode('footnoteReference', { label: token.text ?? '' })
  },

  markdownTokenizer: footnoteTokenizer,

  addInputRules() {
    return [
      new InputRule({
        find: /(?<=.)\[\^([^\]\n]+)\]$/,
        handler: ({ state, range, match }) => {
          const label = match[1]
          const footnoteType = state.schema.nodes.footnoteReference
          if (!label || !footnoteType) return null
          state.tr.replaceWith(range.from, range.to, footnoteType.create({ label }))
        },
      }),
      new InputRule({
        find: /^\[\^([^\]\n]+)\]:$/,
        handler: ({ state, range, match }) => {
          const label = match[1]
          if (!label) return null
          const replacement = `${FOOTNOTE_DEFINITION_SENTINEL}[^${label}]: `
          const tr = state.tr.replaceWith(
            range.from,
            range.to,
            state.schema.text(replacement),
          )
          tr.setSelection(TextSelection.create(tr.doc, range.from + replacement.length))
        },
      }),
    ]
  },
})

const MarkLeafParagraph = Node.create({
  name: 'paragraph',
  priority: 1000,
  group: 'block',
  content: 'inline*',

  parseHTML() {
    return [{ tag: 'p' }]
  },

  renderHTML({ HTMLAttributes }: any) {
    return ['p', HTMLAttributes, 0]
  },

  parseMarkdown(token: any, helpers: any) {
    const tokens = token.tokens || []
    if (tokens.length === 1 && tokens[0].type === 'image') {
      return helpers.parseChildren([tokens[0]])
    }
    const content = helpers.parseInline(tokens)
    // 连续图片行（每行一个 image）会解析为同一段落里的块级 image 与
    // 换行文本混排——image 是块节点，与文本同段属于无效内容：编辑时
    // contentMatchAt 崩溃、删除一张图片会触发内容重建并丢弃全部图片，
    // 且历史未记录（撤销失效）。把段落内容按 image 切分成多个块返回：
    // 内联片段各自成段，image 提升为独立块；紧邻 image 的换行是图片
    // 行分隔符，随之丢弃。
    if (content.some((n: any) => n.type === 'image')) {
      const blocks: any[] = []
      let inlineRun: any[] = []
      const flush = () => {
        if (inlineRun.length > 0) {
          blocks.push(helpers.createNode('paragraph', undefined, inlineRun))
          inlineRun = []
        }
      }
      for (let i = 0; i < content.length; i++) {
        const node = content[i]
        if (node.type === 'image') {
          flush()
          blocks.push(node)
          continue
        }
        const isBreak = node.type === 'hardBreak' || (node.type === 'text' && node.text === '\n')
        if (isBreak) {
          const prevIsImage = i > 0 && content[i - 1].type === 'image'
          const nextIsImage = i + 1 < content.length && content[i + 1].type === 'image'
          if (prevIsImage || nextIsImage) continue
        }
        inlineRun.push(node)
      }
      flush()
      return blocks
    }
    const explicitEmpty = tokens.length === 1
      && tokens[0].type === 'text'
      && (tokens[0].raw === EMPTY_PARAGRAPH_MARKDOWN
        || tokens[0].text === EMPTY_PARAGRAPH_MARKDOWN
        || tokens[0].raw === NBSP_CHAR
        || tokens[0].text === NBSP_CHAR)
    if (explicitEmpty && content.length === 1 && content[0].type === 'text'
      && (content[0].text === EMPTY_PARAGRAPH_MARKDOWN || content[0].text === NBSP_CHAR)) {
      return helpers.createNode('paragraph', undefined, [])
    }
    return helpers.createNode('paragraph', undefined, content)
  },

  renderMarkdown(node: any, helpers: any, context: any) {
    const text = getNodeText(node)
    const footnote = parseFootnoteDefinitionText(text)
    if (!footnote) {
      const content = Array.isArray(node.content) ? node.content : []
      if (content.length === 0) {
        const previousContent = Array.isArray(context?.previousNode?.content) ? context.previousNode.content : []
        const previousNodeIsEmptyParagraph = context?.previousNode?.type === 'paragraph' && previousContent.length === 0
        return previousNodeIsEmptyParagraph ? EMPTY_PARAGRAPH_MARKDOWN : ''
      }
      return helpers.renderChildren(content)
    }
    const prefix = new RegExp(`^\\s*${FOOTNOTE_DEFINITION_SENTINEL}?\\[\\^[^\\]\\n]+\\]:[ \\t]*`).exec(text)
    const content = Array.isArray(node.content) ? node.content : []
    const bodyContent = inlineContentAfterTextOffset(content, prefix?.[0].length ?? 0)
    return `[^${footnote.label}]: ${helpers.renderChildren(bodyContent).trim()}`
  },

  addCommands(): any {
    return {
      setParagraph: () => ({ commands }: any) => commands.setNode(this.name),
    }
  },

  addKeyboardShortcuts() {
    return {
      'Mod-Alt-0': () => this.editor.commands.setParagraph(),
    }
  },
})

const FootnoteDefinitionDecorations = Extension.create({
  name: 'markleafFootnoteDefinitionDecorations',
  addProseMirrorPlugins() {
    return [new Plugin({
      props: {
        decorations(state) {
          const decorations: Decoration[] = []
          state.doc.descendants((node, pos) => {
            const footnote = parseFootnoteDefinitionText(node.textContent)
            if (node.type.name !== 'paragraph' || !footnote) return
            const match = new RegExp(`^\\s*${FOOTNOTE_DEFINITION_SENTINEL}?\\[\\^[^\\]\\n]+\\]:`).exec(node.textContent)
            decorations.push(Decoration.node(pos, pos + node.nodeSize, { class: 'markleaf-footnote-def', 'data-footnote-label': footnote.label }))
            if (match) {
              decorations.push(Decoration.inline(pos + 1, pos + 1 + match[0].length, { class: 'markleaf-footnote-def-prefix' }))
            }
          })
          return decorations.length > 0 ? DecorationSet.create(state.doc, decorations) : DecorationSet.empty
        },
      },
    })]
  },
})

// 表格/图片标题：标题存在节点 caption 属性中，用 widget decoration 渲染。
// 表格标题在表格之上（side:-1）、图片标题在图片之下（side:1），均不参与正文流。
const Caption = Extension.create({
  name: 'markleafCaption',
  addProseMirrorPlugins() {
    return [new Plugin({
      props: {
        decorations(state) {
          const decorations: Decoration[] = []
          state.doc.descendants((node, pos) => {
            const caption = typeof node.attrs.caption === 'string' && node.attrs.caption.length > 0 ? node.attrs.caption : null
            if (!caption) return
            if (node.type.name === 'table') {
              decorations.push(Decoration.widget(pos, () => createCaptionElement(caption, 'table'), { side: -1 }))
            } else if (node.type.name === 'image') {
              decorations.push(Decoration.widget(pos + node.nodeSize, () => createCaptionElement(caption, 'image'), { side: 1 }))
            }
          })
          return decorations.length > 0
            ? DecorationSet.create(state.doc, decorations)
            : DecorationSet.empty
        },
      },
    })]
  },
})

const MermaidCodeBlockControls = Extension.create({
  name: 'markleafMermaidCodeBlockControls',
  addProseMirrorPlugins() {
    const editor = this.editor
    return [new Plugin({
      props: {
        decorations(state) {
          const decorations: Decoration[] = []
          state.doc.descendants((node, pos) => {
            if (!isMermaidCodeBlock(node)) return
            decorations.push(Decoration.widget(pos + 1, () => createMermaidRenderButton(editor, pos), {
              side: -1,
              ignoreSelection: true,
            }))
          })
          return decorations.length > 0
            ? DecorationSet.create(state.doc, decorations)
            : DecorationSet.empty
        },
      },
    })]
  },
})

function createMermaidRenderButton(editor: Editor, position: number): HTMLButtonElement {
  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'markleaf-mermaid-render-button'
  button.contentEditable = 'false'
  button.textContent = mermaidRenderButtonText
  button.addEventListener('mousedown', (event) => {
    event.preventDefault()
    event.stopPropagation()
  })
  button.addEventListener('click', (event) => {
    event.preventDefault()
    event.stopPropagation()
    renderMermaidCodeBlockAt(editor, position)
  })
  return button
}

const CodeBlockControls = Extension.create({
  name: 'markleafCodeBlockControls',
  addProseMirrorPlugins() {
    const editor = this.editor
    return [new Plugin({
      props: {
        decorations(state) {
          const decorations: Decoration[] = []
          state.doc.descendants((node, pos) => {
            if (node.type.name !== 'codeBlock') return
            decorations.push(Decoration.widget(
              pos + 1,
              (_view, getPos) => createCodeBlockControls(editor, () => {
                try {
                  const widgetPosition = getPos()
                  return typeof widgetPosition === 'number' ? widgetPosition - 1 : null
                } catch {
                  return null
                }
              }),
              { side: -1, ignoreSelection: true },
            ))
          })
          return decorations.length > 0
            ? DecorationSet.create(state.doc, decorations)
            : DecorationSet.empty
        },
      },
    })]
  },
})

function createCodeBlockControls(
  editor: Editor,
  getPosition: () => number | null,
): HTMLDivElement {
  const controls = document.createElement('div')
  controls.className = 'markleaf-code-block-controls'
  controls.contentEditable = 'false'

  const copy = document.createElement('button')
  copy.type = 'button'
  copy.className = 'markleaf-code-block-copy'
  // 复制图标：macOS/Android 用内联 SVG（跨平台，无字体依赖），Windows 保留 Segoe 图标。
  if (document.documentElement.classList.contains('markleaf-host-macos')
    || document.documentElement.classList.contains('markleaf-host-android')) {
    copy.innerHTML =
      '<svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">' +
      '<rect x="5.5" y="5.5" width="8" height="8" rx="1.5" stroke="currentColor" stroke-width="1.5"/>' +
      '<path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4V9A1.5 1.5 0 0 0 4 10.5" stroke="currentColor" stroke-width="1.5"/>' +
      '</svg>'
  } else {
    copy.textContent = '\uE8C8'
  }
  copy.tabIndex = -1
  copy.setAttribute('aria-label', editorSharedStrings.copyCodeBlock)

  const language = document.createElement('button')
  language.type = 'button'
  language.className = 'markleaf-code-block-language'
  language.tabIndex = -1

  const stopMouseSelection = (event: MouseEvent): void => {
    event.preventDefault()
    event.stopPropagation()
  }
  copy.addEventListener('mousedown', stopMouseSelection)
  language.addEventListener('mousedown', stopMouseSelection)

  copy.addEventListener('click', (event) => {
    stopMouseSelection(event)
    const position = getPosition()
    if (position === null) return
    const node = editor.state.doc.nodeAt(position)
    if (node?.type.name === 'codeBlock') copyCodeBlockRequested?.(node.textContent)
  })
  language.addEventListener('click', (event) => {
    stopMouseSelection(event)
    if (!editor.isEditable) return
    const position = getPosition()
    if (position === null) return
    const node = editor.state.doc.nodeAt(position)
    if (node?.type.name !== 'codeBlock') return
    const value = typeof node.attrs.language === 'string' ? node.attrs.language : ''
    codeBlockLanguageRequested?.(position, value)
  })

  const initialPosition = getPosition()
  const node = initialPosition === null ? null : editor.state.doc.nodeAt(initialPosition)
  language.textContent = node?.type.name === 'codeBlock' && typeof node.attrs.language === 'string'
    ? node.attrs.language
    : ''
  language.classList.toggle('markleaf-code-block-language-empty', language.textContent.length === 0)
  if (language.textContent.length === 0) {
    language.dataset.placeholder = editorSharedStrings.declareLanguage
    language.setAttribute('aria-label', editorSharedStrings.declareLanguage)
  }
  controls.append(copy, language)
  return controls
}

type CodeHighlightToken = { from: number; to: number; className: string }

const CodeBlockHighlight = Extension.create({
  name: 'markleafCodeBlockHighlight',
  addProseMirrorPlugins() {
    return [new Plugin({
      props: {
        decorations(state) {
          if (!codeHighlightVisible) return DecorationSet.empty
          const decorations: Decoration[] = []
          state.doc.descendants((node, pos) => {
            if (node.type.name !== 'codeBlock' && node.type.name !== 'frontMatter') return
            const language = node.type.name === 'frontMatter'
              ? 'yaml'
              : normalizeCodeLanguage(node.attrs.language)
            if (!language) return
            const text = node.textContent
            for (const token of highlightCode(text, language)) {
              decorations.push(Decoration.inline(
                pos + 1 + token.from,
                pos + 1 + token.to,
                { class: token.className },
              ))
            }
          })
          return decorations.length > 0
            ? DecorationSet.create(state.doc, decorations)
            : DecorationSet.empty
        },
      },
    })]
  },
})

type ExpandedSourceEditor = {
  position: number
  kind: 'mathInline' | 'mathBlock' | 'mermaid'
}

type FormulaSymbol = {
  preview: string
  latex: string
  previewLatex?: string
  plainPreview?: boolean
  separatorBefore?: boolean
  sectionBefore?: keyof SharedEditorStrings
  wrap?: { before: string; after: string; caretOffset: number }
}
type FormulaSymbolGroup = { label: keyof SharedEditorStrings; symbols: FormulaSymbol[] }

const formulaSymbolGroups: FormulaSymbolGroup[] = [
  {
    label: 'formulaGroupGreek',
    symbols: [
      { preview: 'α', latex: '\\alpha' },
      ...[
        ['β', '\\beta'], ['γ', '\\gamma'], ['δ', '\\delta'],
      ['ϵ', '\\epsilon'], ['ζ', '\\zeta'], ['η', '\\eta'], ['θ', '\\theta'],
      ['ι', '\\iota'], ['κ', '\\kappa'], ['λ', '\\lambda'], ['μ', '\\mu'],
      ['ν', '\\nu'], ['ξ', '\\xi'], ['ο', '\\omicron'], ['π', '\\pi'], ['ρ', '\\rho'],
      ['σ', '\\sigma'], ['τ', '\\tau'], ['υ', '\\upsilon'], ['ϕ', '\\phi'],
      ['χ', '\\chi'], ['ψ', '\\psi'], ['ω', '\\omega'], ['Γ', '\\Gamma'],
      ['Δ', '\\Delta'], ['Θ', '\\Theta'], ['Λ', '\\Lambda'], ['Ξ', '\\Xi'],
      ['Π', '\\Pi'], ['Σ', '\\Sigma'], ['Υ', '\\Upsilon'], ['Φ', '\\Phi'],
      ['Ψ', '\\Psi'], ['Ω', '\\Omega'],
      ].map(([preview, latex]) => ({ preview: preview!, latex: latex! })),
    ],
  },
  {
    label: 'formulaGroupOperators',
    symbols: [
      ['×', '\\times'], ['÷', '\\div'], ['±', '\\pm'], ['∓', '\\mp'],
      ['∗', '\\ast'], ['★', '\\star'], ['○', '\\circ'], ['●', '\\bullet'],
      ['⊕', '\\oplus'], ['⊖', '\\ominus'], ['⊘', '\\oslash'],
      ['⊗', '\\otimes'], ['⊙', '\\odot'], ['†', '\\dagger'], ['‡', '\\ddagger'],
      ['∨', '\\vee'], ['∧', '\\wedge'], ['∩', '\\cap'], ['∪', '\\cup'],
      ['⊻', '\\veebar'], ['⊼', '\\barwedge'], ['≀', '\\wr'],
      ['ℜ', '\\Re'], ['ℑ', '\\Im'], ['⊥', '\\perp'], ['⊤', '\\top'],
      ['∞', '\\infty'], ['∂', '\\partial'], ['∇', '\\nabla'],
      ['∀', '\\forall'], ['∃', '\\exists'], ['¬', '\\neg'],
      ['ℵ', '\\aleph'], ['ℏ', '\\hbar'],
      ['∅', '\\emptyset'], ['∖', '\\setminus'], ['△', '\\triangle'],
      ['◇', '\\diamond'], ['∠', '\\angle'], ['⌞', '\\lrcorner'],
      ['⌝', '\\urcorner'], ['⌟', '\\llcorner'], ['⌜', '\\ulcorner'],
    ].map(([preview, latex]) => ({ preview: preview!, latex: latex! })),
  },
  {
    label: 'formulaGroupRelations',
    symbols: [
      ['≤', '\\le'], ['≥', '\\ge'], ['≺', '\\prec'], ['≻', '\\succ'],
      ['⊂', '\\subset'], ['⊃', '\\supset'], ['≪', '\\ll'], ['≫', '\\gg'],
      ['≡', '\\equiv'], ['∼', '\\sim'], ['≃', '\\simeq'], ['≈', '\\approx'],
      ['≠', '\\ne'], ['⊄', '\\nsubseteq'], ['⊆', '\\subseteq'], ['⊇', '\\supseteq'],
      ['⊈', '\\nsubseteq'], ['⊉', '\\nsupseteq'], ['∝', '\\propto'], ['∣', '\\mid'],
    ].map(([preview, latex]) => ({ preview: preview!, latex: latex! })),
  },
  {
    label: 'formulaGroupStructures',
    symbols: [
      ['xₐ', 'x_{a}'], ['xᵇ', 'x^{b}'], ['xᵇₐ', 'x_{a}^{b}'], ['x̄', '\\bar{x}'],
      ['x̃', '\\tilde{x}'], ['a/b', '\\frac{a}{b}'], ['√x', '\\sqrt{x}'],
      ['ⁿ√x', '\\sqrt[n]{x}'],
      ['(x)', '\\left(x\\right)'], ['[x]', '\\left[x\\right]'],
      ['{x}', '\\left\\{x\\right\\}'], ['|x|', '\\left|x\\right|'],
      ['∫', '\\int_{a}^{b}'], ['∫', '\\int_{-\\infty}^{+\\infty}'], ['∫∫', '\\iint_{a}^{b}'], ['∫∫∫', '\\iiint_{a}^{b}'],
      ['∫∫', '\\iint'], ['∫∫∫', '\\iiint'], ['∮', '\\oint'], ['∯', '\\oiint'], ['∰', '\\oiiint'],
      ['∮', '\\oint_{a}^{b}'], ['∯', '\\oiint_{a}^{b}'], ['∰', '\\oiiint_{a}^{b}'],
      ['∏', '\\prod_{a}^{b}'], ['∑', '\\sum_{a}^{b}'], ['lim', '\\lim_{a\\to b}'],
      ['x', '\\vec{}'], ['AB', '\\overrightarrow{}'],
    ].map(([preview, latex]) => ({ preview: preview!, latex: latex! })),
  },
  {
    label: 'formulaGroupFonts',
    symbols: [
      { preview: '\\mathrm{}', previewLatex: '\\mathrm{x}', latex: '\\mathrm{}', plainPreview: true, sectionBefore: 'formulaSectionUpright', wrap: { before: '\\mathrm{', after: '}', caretOffset: '\\mathrm{'.length } },
      { preview: 'e', latex: '\\mathrm{e}' },
      { preview: 'i', latex: '\\mathrm{i}' },
      { preview: 'dx', latex: '\\,\\mathrm{d}x' },
      { preview: '\\mathrm{e}^{\\mathrm{i}x}', previewLatex: '\\mathrm{e}^{\\mathrm{i}x}', latex: '\\mathrm{e}^{\\mathrm{i}}', wrap: { before: '\\mathrm{e}^{\\mathrm{i}', after: '}',caretOffset: '\\mathrm{e}^{\\mathrm{i}'.length } },
      { preview: '\\mathbb{}', previewLatex: '\\mathbb{R}', latex: '\\mathbb{}', plainPreview: true, sectionBefore: 'formulaSectionBlackboard', separatorBefore: true, wrap: { before: '\\mathbb{', after: '}', caretOffset: '\\mathbb{'.length } },
      { preview: 'C', latex: '\\mathbb{C}' },
      { preview: 'N', latex: '\\mathbb{N}' },
      { preview: 'Q', latex: '\\mathbb{Q}' },
      { preview: 'R', latex: '\\mathbb{R}' },
      { preview: 'Z', latex: '\\mathbb{Z}' },
      { preview: '\\mathcal{}', previewLatex: '\\mathcal{A}', latex: '\\mathcal{}', plainPreview: true, sectionBefore: 'formulaSectionCalligraphic', separatorBefore: true, wrap: { before: '\\mathcal{', after: '}', caretOffset: '\\mathcal{'.length } },
      { preview: 'A', latex: '\\mathcal{A}' },
      { preview: 'F', latex: '\\mathcal{F}' },
      { preview: 'L', latex: '\\mathcal{L}' },
      { preview: 'R', latex: '\\mathcal{R}' },
      { preview: '\\mathscr{}', previewLatex: '\\mathscr{A}', latex: '\\mathscr{}', plainPreview: true, sectionBefore: 'formulaSectionScript', separatorBefore: true, wrap: { before: '\\mathscr{', after: '}', caretOffset: '\\mathscr{'.length } },
      { preview: 'B', latex: '\\mathscr{B}' },
      { preview: 'E', latex: '\\mathscr{E}' },
      { preview: 'F', latex: '\\mathscr{F}' },
      { preview: 'H', latex: '\\mathscr{H}' },
      { preview: 'L', latex: '\\mathscr{L}' },
      { preview: 'M', latex: '\\mathscr{M}' },
      { preview: 'R', latex: '\\mathscr{R}' },
    ],
  },
  {
    label: 'formulaGroupBlocks',
    symbols: [
      { preview: 'align', previewLatex: '\\begin{aligned}a&=b\\end{aligned}', latex: '\\begin{align}\n  \n\\end{align}', sectionBefore: 'formulaSectionAlignment', wrap: { before: '\\begin{align}\n  ', after: '\n\\end{align}', caretOffset: '\\begin{align}\n  '.length } },
      { preview: 'cases', previewLatex: '\\begin{cases}a\\\\b\\end{cases}', latex: '\\begin{cases}\n  \n\\end{cases}', wrap: { before: '\\begin{cases}\n  ', after: '\n\\end{cases}', caretOffset: '\\begin{cases}\n  '.length } },
      { preview: 'boxed', previewLatex: '\\boxed{x}', latex: '\\boxed{}', sectionBefore: 'formulaSectionWrappers', separatorBefore: true, wrap: { before: '\\boxed{', after: '}', caretOffset: '\\boxed{'.length } },
      { preview: 'overbrace', previewLatex: '\\overbrace{\\cdots}^{\\cdots}', latex: '\\overbrace{}^{}',  wrap: { before: '\\overbrace{', after: '}^{}', caretOffset: '\\overbrace{'.length } },
      { preview: 'underbrace', previewLatex: '\\underbrace{\\cdots}_{\\cdots}', latex: '\\underbrace{}_{}',  wrap: { before: '\\underbrace{', after: '}_{}', caretOffset: '\\underbrace{'.length } },
      { preview: 'matrix', previewLatex: '\\begin{pmatrix}a&b\\\\c&d\\end{pmatrix}', latex: '\\begin{matrix}\n  \n\\end{matrix}', sectionBefore: 'formulaSectionMatrices', separatorBefore: true, wrap: { before: '\\begin{matrix}\n  ', after: '\n\\end{matrix}', caretOffset: '\\begin{matrix}\n  '.length } },
      { preview: '[ ]', previewLatex: '\\begin{bmatrix}a&b\\\\c&d\\end{bmatrix}', latex: '\\begin{bmatrix}\n  \n\\end{bmatrix}', wrap: { before: '\\begin{bmatrix}\n  ', after: '\n\\end{bmatrix}', caretOffset: '\\begin{bmatrix}\n  '.length } },
      { preview: '| |', previewLatex: '\\begin{vmatrix}a&b\\\\c&d\\end{vmatrix}', latex: '\\begin{vmatrix}\n  \n\\end{vmatrix}', wrap: { before: '\\begin{vmatrix}\n  ', after: '\n\\end{vmatrix}', caretOffset: '\\begin{vmatrix}\n  '.length } },
      { preview: '‖ ‖', previewLatex: '\\begin{Vmatrix}a&b\\\\c&d\\end{Vmatrix}', latex: '\\begin{Vmatrix}\n  \n\\end{Vmatrix}', wrap: { before: '\\begin{Vmatrix}\n  ', after: '\n\\end{Vmatrix}', caretOffset: '\\begin{Vmatrix}\n  '.length } },

    ],
  },
  {
    label: 'formulaGroupArrowsDots',
    symbols: [
      ['←', '\\leftarrow'], ['→', '\\rightarrow'], ['↔', '\\leftrightarrow'],
      ['⇐', '\\Leftarrow'], ['⇒', '\\Rightarrow'], ['⇔', '\\Leftrightarrow'],
      ['↑', '\\uparrow'], ['↓', '\\downarrow'], ['⇑', '\\Uparrow'],
      ['⇓', '\\Downarrow'], ['⇕', '\\Updownarrow'],
      ['⋯', '\\cdots'], ['⋮', '\\vdots'], ['⋱', '\\ddots'], ['⋅', '\\cdot'],
    ].map(([preview, latex]) => ({ preview: preview!, latex: latex! })),
  },
]

formulaSymbolGroups[0]!.symbols.push(
  { preview: 'ε', latex: '\\varepsilon', separatorBefore: true, sectionBefore: 'formulaSectionVariants' },
  { preview: 'ϑ', latex: '\\vartheta' },
  { preview: 'ϰ', latex: '\\varkappa' },
  { preview: 'ϖ', latex: '\\varpi' },
  { preview: 'ϱ', latex: '\\varrho' },
  { preview: 'ς', latex: '\\varsigma' },
  { preview: 'φ', latex: '\\varphi' },
  { preview: '𝛤', latex: '\\varGamma', separatorBefore: true },
  { preview: '𝛥', latex: '\\varDelta' },
  { preview: '𝛩', latex: '\\varTheta' },
  { preview: '𝛬', latex: '\\varLambda' },
  { preview: '𝛯', latex: '\\varXi' },
  { preview: '𝛱', latex: '\\varPi' },
  { preview: '𝛴', latex: '\\varSigma' },
  { preview: '𝛶', latex: '\\varUpsilon' },
  { preview: '𝛷', latex: '\\varPhi' },
  { preview: '𝛹', latex: '\\varPsi' },
  { preview: '𝛺', latex: '\\varOmega' },
)

// ⟨x⟩ 与 \left|x\right| 相邻，但它在选区上要包成 `\langle x \rangle`，
// 因此必须带 wrap 模板，而不是像其它符号那样只插入固定文本。
const structureSymbolList = formulaSymbolGroups[3]!.symbols
structureSymbolList.splice(
  structureSymbolList.findIndex(symbol => symbol.latex === '\\left|x\\right|') + 1,
  0,
  {
    preview: '⟨x⟩',
    previewLatex: '\\langle x \\rangle',
    latex: '\\langle  \\rangle',
    wrap: { before: '\\langle ', after: ' \\rangle', caretOffset: '\\langle '.length },
  },
)

const structureSymbols = formulaSymbolGroups[3]!.symbols
const markStructureSection = (latex: string, section: keyof SharedEditorStrings, separatorBefore = true) => {
  const symbol = structureSymbols.find((item) => item.latex === latex)
  if (symbol) {
    symbol.sectionBefore = section
    symbol.separatorBefore = separatorBefore
  }
}
markStructureSection('x_{a}', 'formulaSectionScriptsDecorations', false)
markStructureSection('\\frac{a}{b}', 'formulaSectionFractionsRoots')
markStructureSection('\\left(x\\right)', 'formulaSectionBrackets')
markStructureSection('\\int_{a}^{b}', 'formulaSectionIntegrals')
const vectorSymbol = structureSymbols.find((symbol) => symbol.latex === '\\vec{}')
if (vectorSymbol) {
  vectorSymbol.sectionBefore = 'formulaSectionVectors'
  vectorSymbol.separatorBefore = true
  vectorSymbol.previewLatex = '\\vec{x}'
  vectorSymbol.wrap = { before: '\\vec{', after: '}', caretOffset: '\\vec{'.length }
}
const overVectorSymbol = structureSymbols.find((symbol) => symbol.latex === '\\overrightarrow{}')
if (overVectorSymbol) {
  overVectorSymbol.previewLatex = '\\overrightarrow{AB}'
  overVectorSymbol.wrap = { before: '\\overrightarrow{', after: '}', caretOffset: '\\overrightarrow{'.length }
}

const expandedSourceEditorKey = new PluginKey<ExpandedSourceEditor | null>('markleaf-expanded-source-editor')
const expandedSourceElements = new WeakMap<Editor, HTMLElement>()

function expandedSourceElement(editor: Editor): HTMLElement | undefined {
  const element = expandedSourceElements.get(editor)
  return expandedSourceEditorKey.getState(editor.state) && element?.isConnected ? element : undefined
}

/** All hosts send ordinary editor commands, including when a formula source is open. */
function executeExpandedSourceCommand(editor: Editor, command: string, text?: string): boolean | undefined {
  const code = expandedSourceElement(editor)
  if (!code || !['undo', 'redo', 'selectAll', 'deleteSelection', 'pasteText', 'pasteHtml'].includes(command)) return undefined
  const selection = getCodeSelectionOffsets(code)
  if (command === 'selectAll') {
    code.focus({ preventScroll: true })
    setCodeSelectionOffsets(code, 0, code.textContent?.length ?? 0)
    return true
  }
  if (!editor.isEditable) return false
  if (command === 'undo' || command === 'redo') {
    const success = command === 'undo' ? editor.commands.undo() : editor.commands.redo()
    if (success) {
      code.focus({ preventScroll: true })
      const size = code.textContent?.length ?? 0
      setCodeSelectionOffsets(code, Math.min(selection.anchor, size), Math.min(selection.focus, size))
    }
    return success
  }
  if (command !== 'deleteSelection' && text === undefined) return false
  if (command === 'deleteSelection' && selection.from === selection.to) return false
  const replacement = command === 'deleteSelection' ? '' : command === 'pasteHtml'
    ? new DOMParser().parseFromString(text!, 'text/html').body.textContent ?? '' : text!
  const current = code.textContent ?? ''
  code.textContent = current.slice(0, selection.from) + replacement + current.slice(selection.to)
  code.focus({ preventScroll: true })
  setCodeSelectionOffsets(code, selection.from + replacement.length, selection.from + replacement.length)
  code.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: replacement }))
  return true
}


function positionFormulaSymbolPanels(toolbar: HTMLElement): void {
  const toolbarRect = toolbar.getBoundingClientRect()
  for (const panel of toolbar.querySelectorAll<HTMLElement>('.markleaf-formula-symbol-panel:not([hidden])')) {
    const below = Math.max(0, window.innerHeight - toolbarRect.bottom - 13)
    const above = Math.max(0, toolbarRect.top - 13)
    const openAbove = below < Math.min(panel.scrollHeight, 260) && above > below
    panel.style.top = openAbove ? 'auto' : 'calc(100% + 5px)'
    panel.style.bottom = openAbove ? 'calc(100% + 5px)' : 'auto'
    panel.style.maxHeight = `${Math.min(420, openAbove ? above : below)}px`
    const width = panel.getBoundingClientRect().width
    panel.style.left = `${Math.max(8, Math.min(toolbarRect.left, window.innerWidth - width - 8)) - toolbarRect.left}px`
  }
}

function createFormulaSymbolToolbar(
  code: HTMLElement,
  editor: Editor,
  position: number,
): HTMLElement {
  const toolbar = document.createElement('div')
  toolbar.className = 'markleaf-formula-symbol-toolbar'
  toolbar.addEventListener('pointerdown', (event) => event.stopPropagation())
  toolbar.addEventListener('click', (event) => event.stopPropagation())

  const groups = document.createElement('div')
  groups.className = 'markleaf-formula-symbol-groups'
  const label = document.createElement('span')
  label.className = 'markleaf-formula-symbol-toolbar-label'
  label.textContent = formulaInputAssistantText
  toolbar.append(label)
  const panels: HTMLElement[] = []
  const buttons: HTMLButtonElement[] = []
  const mathPreviews: Array<{ button: HTMLButtonElement; latex: string }> = []

  const insertSymbol = (symbol: FormulaSymbol) => {
    if (!editor.isEditable) return
    const current = editor.state.doc.nodeAt(position)
    if (!current || (current.type.name !== 'mathInline' && current.type.name !== 'mathBlock')) return
    const source = current.textContent
    const selection = getCodeSelectionOffsets(code)
    let nextSource: string
    let nextCaret: number
    if (symbol.wrap) {
      const selectedText = source.slice(selection.from, selection.to)
      nextSource = source.slice(0, selection.from)
        + symbol.wrap.before + selectedText + symbol.wrap.after
        + source.slice(selection.to)
      nextCaret = selection.from + symbol.wrap.before.length
        + (selectedText.length > 0 ? selectedText.length + symbol.wrap.after.length : 0)
    } else {
      nextSource = source.slice(0, selection.to) + symbol.latex + source.slice(selection.to)
      nextCaret = selection.to + symbol.latex.length
    }
    const replacement = current.type.create(
      current.attrs,
      nextSource.length > 0 ? editor.state.schema.text(nextSource) : undefined,
    )
    editor.view.dispatch(editor.state.tr
      .replaceWith(position, position + current.nodeSize, replacement)
      .setMeta(expandedSourceEditorKey, {
        position,
        kind: current.type.name,
      }))
    code.textContent = nextSource
    renderEditableCodeHighlight(code, nextSource, 'latex')
    code.focus()
    setCaretOffset(code, nextCaret)
  }

  for (const [groupIndex, group] of formulaSymbolGroups.entries()) {
    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'markleaf-formula-symbol-group-button'
    const groupLabel = editorSharedStrings[group.label]
    button.textContent = ['αβΔ', '×÷±', '≤≠', '√()', '𝔸', '{&=', '←↑'][groupIndex] ?? groupLabel
    button.title = groupLabel
    button.setAttribute('aria-label', groupLabel)
    button.disabled = !editor.isEditable

    const panel = document.createElement('div')
    panel.className = `markleaf-formula-symbol-panel markleaf-formula-symbol-panel-${groupIndex}`
    panel.hidden = true
    let sectionGroup: HTMLDivElement | null = null
    for (const symbol of group.symbols) {
      if (symbol.sectionBefore) {
        if (symbol.separatorBefore) {
          const separator = document.createElement('div')
          separator.className = 'markleaf-formula-symbol-separator'
          panel.append(separator)
        }
        sectionGroup = document.createElement('div')
        sectionGroup.className = 'markleaf-formula-symbol-section-group'
        const section = document.createElement('div')
        section.className = 'markleaf-formula-symbol-section'
        section.textContent = editorSharedStrings[symbol.sectionBefore]
        sectionGroup.append(section)
        panel.append(sectionGroup)
      } else if (symbol.separatorBefore) {
        const separator = document.createElement('div')
        separator.className = 'markleaf-formula-symbol-separator'
        panel.append(separator)
        sectionGroup = null
      }
      const symbolButton = document.createElement('button')
      symbolButton.type = 'button'
      symbolButton.className = 'markleaf-formula-symbol-button'
      if (symbol.plainPreview) {
        symbolButton.textContent = symbol.preview
      } else {
        symbolButton.textContent = symbol.preview
        mathPreviews.push({ button: symbolButton, latex: symbol.previewLatex ?? symbol.latex })
      }
      symbolButton.title = symbol.latex
      symbolButton.setAttribute('aria-label', `${symbol.preview} ${symbol.latex}`)
      symbolButton.disabled = !editor.isEditable
      symbolButton.addEventListener('mousedown', (event) => {
        if (event.button !== 0) return
        event.preventDefault()
        event.stopPropagation()
        insertSymbol(symbol)
      })
      ;(sectionGroup ?? panel).append(symbolButton)
    }

    button.addEventListener('mousedown', (event) => {
      if (event.button !== 0) return
      event.preventDefault()
      event.stopPropagation()
      for (const [index, other] of panels.entries()) {
        other.hidden = index !== groupIndex || !other.hidden
        buttons[index]?.classList.toggle('markleaf-formula-symbol-group-active', !other.hidden)
      }
      positionFormulaSymbolPanels(toolbar)
    })
    groups.append(button)
    toolbar.append(panel)
    panels.push(panel)
    buttons.push(button)
  }

  void preloadMathRenderer().then(() => {
    for (const { button, latex } of mathPreviews) {
      if (!button.isConnected) continue
      button.innerHTML = renderMathToString(latex) ?? button.textContent ?? ''
    }
  })

  toolbar.append(groups)
  return toolbar
}

/// Android 触屏宿主: 由 editor-web 在启动时按 chrome.webview.hostPlatform 打标记。
function isAndroidTouchHost(): boolean {
  return typeof document !== 'undefined'
    && document.documentElement.classList.contains('markleaf-host-android')
}

function createExpandedSourceEditor(
  editor: Editor,
  position: number,
  kind: ExpandedSourceEditor['kind'],
  preventScroll = false,
): { dom: HTMLElement; code: HTMLElement; dispose: () => void } {
  const wrapper = document.createElement('div')
  wrapper.className = `editor-tooltip markleaf-expanded-source markleaf-expanded-source-${kind} markleaf-expanded-source-enter`
  wrapper.contentEditable = 'false'

  const themeContext = document.createElement('div')
  themeContext.className = 'markleaf-document markleaf-expanded-source-theme'

  const pre = document.createElement('pre')
  pre.className = 'markleaf-expanded-source-code'
  const code = document.createElement('code')
  code.className = `markleaf-expanded-source-editor ${kind === 'mermaid' ? 'language-mermaid' : 'language-latex'}`
  expandedSourceElements.set(editor, code)
  const editable = editor.isEditable
  code.contentEditable = editable ? 'true' : 'false'
  code.spellcheck = false
  code.draggable = false
  const initialSource = editor.state.doc.nodeAt(position)?.textContent ?? ''
  code.textContent = initialSource
  pre.append(code)
  themeContext.append(pre)
  if (editable && (kind === 'mathInline' || kind === 'mathBlock')) {
    themeContext.append(createFormulaSymbolToolbar(code, editor, position))
  }
  wrapper.append(themeContext)

  wrapper.addEventListener('pointerdown', (event) => event.stopPropagation())
  wrapper.addEventListener('click', (event) => event.stopPropagation())

  const stopEditorEvent = (event: Event) => event.stopPropagation()
  for (const eventName of [
    'mousedown', 'mouseup', 'click', 'dblclick', 'contextmenu',
    'keydown', 'keyup', 'keypress', 'beforeinput', 'paste', 'cut', 'copy',
    'compositionstart', 'compositionupdate', 'compositionend',
  ]) {
    if (eventName === 'contextmenu') continue
    code.addEventListener(eventName, stopEditorEvent)
  }
  code.addEventListener('contextmenu', (event) => {
    const contextMenu = sourceContextMenus.get(editor)
    if (!contextMenu) return
    // Android 触屏: 与正文一致,把 contextmenu 让给系统(长按选字后由系统弹出
    // 选择工具条),改由双击打开编辑器菜单。源码区是纯文本 contenteditable,
    // 选中文字后长按不会派发到这里的 contextmenu,菜单因此打不开。
    if (isAndroidTouchHost()) return
    event.preventDefault()
    event.stopPropagation()
    contextMenu({ clientX: event.clientX, clientY: event.clientY })
  })
  // Android 触屏: 双击打开源码区菜单,与正文的双击语义一致。
  code.addEventListener('dblclick', (event) => {
    if (!isAndroidTouchHost()) return
    const contextMenu = sourceContextMenus.get(editor)
    if (!contextMenu) return
    event.preventDefault()
    event.stopPropagation()
    contextMenu({ clientX: event.clientX, clientY: event.clientY })
  })
  // 源码区 DOM 选区变化: 触屏宿主据此显示选择工具条。选区不属于 ProseMirror,
  // 只能从 DOM 取矩形; 选区不在源码区内时视为无选区。
  const reportSourceSelection = () => {
    const handler = sourceSelectionHandlers.get(editor)
    if (!handler) return
    const domSelection = code.ownerDocument.getSelection()
    if (!domSelection || domSelection.isCollapsed || domSelection.rangeCount === 0) {
      handler({ rect: null, hasSelection: false })
      return
    }
    const range = domSelection.getRangeAt(0)
    if (!code.contains(range.startContainer) || !code.contains(range.endContainer)) {
      handler({ rect: null, hasSelection: false })
      return
    }
    const bounds = range.getBoundingClientRect()
    handler({
      rect: { x: bounds.left, y: bounds.top, w: Math.max(4, bounds.width), h: Math.max(8, bounds.height) },
      hasSelection: !domSelection.isCollapsed,
    })
  }
  code.ownerDocument.addEventListener('selectionchange', reportSourceSelection)
  // Android WebView 对 contenteditable 的选区变化不一定派发 selectionchange,
  // 长按/拖动手柄结束时补一次上报。
  code.addEventListener('pointerup', reportSourceSelection)
  code.addEventListener('keyup', reportSourceSelection)
  code.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' || (kind !== 'mermaid' && event.key === 'Enter'
      && event.ctrlKey && !event.altKey)) {
      event.preventDefault()
      event.stopPropagation()
      const expanded = expandedSourceEditorKey.getState(editor.state)
      const node = expanded ? editor.state.doc.nodeAt(expanded.position) : null
      if (!expanded || !node || node.type.name !== expanded.kind) return
      const afterNode = Math.min(
        expanded.position + node.nodeSize,
        editor.state.doc.content.size,
      )
      editor.view.dispatch(editor.state.tr
        .setSelection(TextSelection.near(editor.state.doc.resolve(afterNode), 1))
        .setMeta(expandedSourceEditorKey, null)
        .scrollIntoView())
      editor.commands.focus()
      return
    }
    if (kind !== 'mermaid' && !event.altKey && !event.ctrlKey && !event.metaKey
      && (event.key === 'Home' || event.key === 'End')) {
      event.preventDefault()
      event.stopPropagation()
      const selection = getCodeSelectionOffsets(code)
      const destination = event.key === 'Home' ? 0 : (code.textContent?.length ?? 0)
      // Shift+Home/End 保持 anchor 不动、只移动 focus，与原生文本框一致。
      setCodeSelectionOffsets(code, event.shiftKey ? selection.anchor : destination, destination)
      return
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a' && !event.altKey) {
      event.preventDefault()
      event.stopPropagation()
      const selection = window.getSelection()
      const range = document.createRange()
      range.selectNodeContents(code)
      selection?.removeAllRanges()
      selection?.addRange(range)
      return
    }
    if (!editor.isEditable || (!event.ctrlKey && !event.metaKey) || event.altKey) return
    const key = event.key.toLowerCase()
    if (key !== 'z' && key !== 'y') return
    event.preventDefault()
    event.stopPropagation()
    const success = key === 'z' ? editor.commands.undo() : editor.commands.redo()
    if (!success) return
    const updated = editor.state.doc.nodeAt(position)
    if (!updated || updated.type.name !== kind) return
    const source = updated.textContent
    code.textContent = source
    refreshHighlight(source)
    setCaretOffset(code, Math.min(source.length, getCaretOffset(code)))
  })
  code.addEventListener('dragstart', (event) => {
    event.preventDefault()
    event.stopPropagation()
  })
  let composing = false
  const language = kind === 'mermaid' ? 'mermaid' : 'latex'
  const refreshHighlight = (source: string, caretOffset?: number) => {
    renderEditableCodeHighlight(code, source, language, caretOffset)
  }
  code.addEventListener('compositionstart', () => { composing = true })
  code.addEventListener('compositionend', () => {
    // IME compositionend may fire before the browser commits the final
    // caret position (especially for full-width punctuation). Rebuilding
    // the highlighted DOM here can therefore move the caret to the end.
    // The following input event reads the committed position and refreshes
    // the highlight without losing it.
    composing = false
  })
  code.addEventListener('input', () => {
    if (!editor.isEditable) return
    const current = editor.state.doc.nodeAt(position)
    if (!current || current.type.name !== kind) return
    const source = code.textContent ?? ''
    const selection = getCodeSelectionOffsets(code)
    const caretOffset = getCaretOffset(code)
    const replacement = current.type.create(
      current.attrs,
      source.length > 0 ? editor.state.schema.text(source) : undefined,
    )
    editor.view.dispatch(editor.state.tr
      .replaceWith(position, position + current.nodeSize, replacement)
      .setMeta(expandedSourceEditorKey, { position, kind }))
    // 高亮重绘会重建文本节点，必须把选区（含反选方向）原样回填。
    if (!composing) {
      refreshHighlight(source, caretOffset)
      setCodeSelectionOffsets(code, selection.anchor, selection.focus)
    }
  })
  window.requestAnimationFrame(() => {
    if (!code.isConnected) return
    refreshHighlight(initialSource)
    if (editable) {
      code.focus({ preventScroll })
      setCaretOffset(code, initialSource.length)
    }
  })
  return { dom: wrapper, code, dispose: () => code.ownerDocument.removeEventListener('selectionchange', reportSourceSelection) }
}

function positionExpandedSourceEditor(editor: Editor, position: number, overlay: HTMLElement): void {
  const anchor = editor.view.nodeDOM(position)
  if (!(anchor instanceof HTMLElement)) return
  const anchorRect = anchor.getBoundingClientRect()
  const documentRect = editor.view.dom.getBoundingClientRect()
  const gap = 6
  const viewportPadding = 8
  const availableWidth = Math.max(0, window.innerWidth - viewportPadding * 2)
  const width = Math.min(documentRect.width, availableWidth)
  overlay.style.width = `${width}px`
  overlay.hidden = false
  const overlayWidth = overlay.getBoundingClientRect().width || width
  const left = Math.max(viewportPadding, Math.min(documentRect.left, window.innerWidth - viewportPadding - overlayWidth))
  const overlayHeight = overlay.getBoundingClientRect().height
  const below = anchorRect.bottom + gap
  const above = anchorRect.top - gap - overlayHeight
  const maxTop = Math.max(viewportPadding, window.innerHeight - viewportPadding - overlayHeight)
  const top = below <= maxTop ? below : above >= viewportPadding ? above : maxTop
  overlay.style.left = `${left}px`
  overlay.style.top = `${Math.max(viewportPadding, top)}px`
  const toolbar = overlay.querySelector<HTMLElement>('.markleaf-formula-symbol-toolbar')
  if (toolbar) positionFormulaSymbolPanels(toolbar)
}

const ExpandedSourceEditor = Extension.create({
  name: 'markleafExpandedSourceEditor',
  addProseMirrorPlugins() {
    const editor = this.editor
    return [new Plugin({
      key: expandedSourceEditorKey,
      state: {
        init: () => null,
        apply: (transaction, value: ExpandedSourceEditor | null) => {
          const meta = transaction.getMeta(expandedSourceEditorKey) as ExpandedSourceEditor | null | undefined
          if (meta !== undefined) return meta
          if (value === null) return null
          return { ...value, position: transaction.mapping.map(value.position, -1) }
        },
      },
      view: () => {
        let overlay: HTMLElement | null = null
        let current: ExpandedSourceEditor | null = null
        let disposeExpandedSource: (() => void) | null = null
        let closing = false
        const collapse = () => {
          if (expandedSourceEditorKey.getState(editor.state) === null) return
          editor.view.dispatch(editor.state.tr.setMeta(expandedSourceEditorKey, null).setMeta('skipTrailingNode', true))
        }
        const removeOverlay = () => {
          disposeExpandedSource?.()
          disposeExpandedSource = null
          overlay?.remove()
          overlay = null
          current = null
          closing = false
        }
        const animateOverlayOut = () => {
          if (!overlay || closing) return
          closing = true
          const target = overlay
          target.classList.remove('markleaf-expanded-source-enter')
          // Force a new animation cycle after the enter animation has finished.
          // Without a reflow, Chromium may keep the previous animation state
          // and skip the reverse animation entirely.
          void target.offsetWidth
          target.classList.add('markleaf-expanded-source-exit')
          let finished = false
          const finish = () => {
            if (finished) return
            finished = true
            if (overlay === target) removeOverlay()
          }
          target.addEventListener('animationend', finish, { once: true })
          window.setTimeout(finish, 240)
        }
        const reposition = () => {
          if (overlay && current) positionExpandedSourceEditor(editor, current.position, overlay)
        }
        const handleOutsidePointer = (event: PointerEvent) => {
          if (overlay && event.composedPath().includes(overlay)) return
          // Clicking the formula that owns the open editor is the toggle-off
          // gesture. Let the click handler collapse it directly; otherwise
          // this document-level listener collapses first and the click handler
          // immediately opens it again, producing a visible flash.
          if (overlay && current) {
            const anchor = editor.view.nodeDOM(current.position)
            if (anchor && event.composedPath().includes(anchor)) return
          }
          collapse()
        }
        const handleViewportChange = () => reposition()
        const handleMermaidRender = () => window.requestAnimationFrame(reposition)
        document.addEventListener('pointerdown', handleOutsidePointer)
        window.addEventListener('resize', handleViewportChange)
        window.addEventListener('scroll', handleViewportChange, true)
        window.addEventListener('markleaf-mermaid-rendered', handleMermaidRender)
        return {
          update: (view) => {
            const expanded = expandedSourceEditorKey.getState(view.state)
            if (!expanded) {
              animateOverlayOut()
              return
            }
            const node = view.state.doc.nodeAt(expanded.position)
            if (!node || node.type.name !== expanded.kind) {
              collapse()
              return
            }
            if (overlay && current?.position === expanded.position && current.kind === expanded.kind) {
              current = expanded
              if (closing) {
                closing = false
                overlay.classList.remove('markleaf-expanded-source-exit')
                overlay.classList.add('markleaf-expanded-source-enter')
              }
              const node = view.state.doc.nodeAt(expanded.position)
              if (node && node.type.name === expanded.kind
                && overlay.querySelector('.markleaf-expanded-source-editor') instanceof HTMLElement) {
                const code = overlay.querySelector('.markleaf-expanded-source-editor') as HTMLElement
                if (code.textContent !== node.textContent) {
                  const source = node.textContent
                  code.textContent = source
                  renderEditableCodeHighlight(
                    code,
                    source,
                    expanded.kind === 'mermaid' ? 'mermaid' : 'latex',
                  )
                }
              }
              reposition()
              return
            }
            removeOverlay()
            current = expanded
            const created = createExpandedSourceEditor(editor, expanded.position, expanded.kind)
            overlay = created.dom
            overlay.hidden = true
            document.body.append(overlay)
            positionExpandedSourceEditor(editor, expanded.position, overlay)
            disposeExpandedSource = created.dispose
          },
          destroy: () => {
            document.removeEventListener('pointerdown', handleOutsidePointer)
            window.removeEventListener('resize', handleViewportChange)
            window.removeEventListener('scroll', handleViewportChange, true)
            window.removeEventListener('markleaf-mermaid-rendered', handleMermaidRender)
            removeOverlay()
          },
        }
      },
    })]
  },
})

export function expandSourceEditor(
  editor: Editor,
  position: number,
  kind: ExpandedSourceEditor['kind'],
): boolean {
  const node = editor.state.doc.nodeAt(position)
  if (!node || node.type.name !== kind) return false
  const current = expandedSourceEditorKey.getState(editor.state)
  if (current?.position === position && current.kind === kind) return true
  editor.view.dispatch(editor.state.tr.setMeta(expandedSourceEditorKey, { position, kind }).setMeta('skipTrailingNode', true))
  return true
}

export function isSourceEditorExpanded(
  editor: Editor,
  position: number,
  kind: ExpandedSourceEditor['kind'],
): boolean {
  const current = expandedSourceEditorKey.getState(editor.state)
  return current?.position === position && current.kind === kind
}

export function hasExpandedSourceEditor(editor: Editor): boolean {
  return expandedSourceEditorKey.getState(editor.state) !== null
}

export function collapseSourceEditor(editor: Editor): boolean {
  if (expandedSourceEditorKey.getState(editor.state) === null) return false
  editor.view.dispatch(editor.state.tr.setMeta(expandedSourceEditorKey, null).setMeta('skipTrailingNode', true))
  return true
}

function normalizeCodeLanguage(value: unknown): string {
  const language = typeof value === 'string' ? value.trim().toLowerCase() : ''
  return ({
    js: 'javascript',
    jsx: 'javascript',
    mjs: 'javascript',
    cjs: 'javascript',
    ts: 'typescript',
    tsx: 'typescript',
    py: 'python',
    rb: 'ruby',
    sh: 'shell',
    bash: 'shell',
    zsh: 'shell',
    ps1: 'powershell',
    pwsh: 'powershell',
    'c++': 'cpp',
    cc: 'cpp',
    cs: 'csharp',
    'c#': 'csharp',
    cpp: 'cpp',
    cxx: 'cpp',
    hpp: 'cpp',
    'objective-c': 'objectivec',
    objc: 'objectivec',
    m: 'objectivec',
    mm: 'objectivec',
    rs: 'rust',
    sv: 'systemverilog',
    html: 'markup',
    htm: 'markup',
    xml: 'markup',
    xaml: 'markup',
    md: 'markdown',
    tex: 'latex',
    yml: 'yaml',
  } as Record<string, string>)[language] ?? language
}

export function supportsCodeHighlighting(language: string): boolean {
  return getCodeHighlightRules(normalizeCodeLanguage(language)) !== null
}

function highlightCode(text: string, language: string): CodeHighlightToken[] {
  const rules = getCodeHighlightRules(language)
  if (!rules) return []
  const tokens: CodeHighlightToken[] = []
  for (const rule of rules) {
    const regex = new RegExp(rule.pattern.source, rule.pattern.flags.includes('g') ? rule.pattern.flags : `${rule.pattern.flags}g`)
    let match: RegExpExecArray | null
    while ((match = regex.exec(text)) !== null) {
      const value = match[1] ?? match[0]
      if (!value) {
        regex.lastIndex += 1
        continue
      }
      const from = match.index + match[0].indexOf(value)
      tokens.push({ from, to: from + value.length, className: rule.className })
    }
  }
  const highlighted = removeOverlappingHighlightTokens(tokens)
  if (language === 'latex' || language === 'yaml') {
    highlighted.push(...findMismatchedBrackets(text, highlighted, language))
  }
  return highlighted.sort((a, b) => a.from - b.from || b.to - a.to)
}

function findMismatchedBrackets(
  text: string,
  ignored: CodeHighlightToken[],
  language: 'latex' | 'yaml',
): CodeHighlightToken[] {
  const stack: Array<{ character: string; position: number }> = []
  const errors: CodeHighlightToken[] = []
  const pairs: Record<string, string> = { '(': ')', '[': ']', '{': '}' }
  const closing = new Set(Object.values(pairs))
  const isIgnored = (position: number) => ignored.some(token => position >= token.from && position < token.to
    && (token.className === 'ml-code-string' || token.className === 'ml-code-comment'))

  for (let position = 0; position < text.length; position += 1) {
    const character = text[position]!
    if (!(character in pairs) && !closing.has(character)) continue
    if (isIgnored(position)) continue
    if (language === 'latex' && position > 0 && text[position - 1] === '\\') continue
    if (character in pairs) {
      stack.push({ character, position })
      continue
    }
    const latest = stack.at(-1)
    if (!latest || pairs[latest.character] !== character) {
      errors.push({ from: position, to: position + 1, className: 'ml-code-invalid' })
      continue
    }
    stack.pop()
  }
  return errors.concat(stack.map(entry => ({
    from: entry.position,
    to: entry.position + 1,
    className: 'ml-code-invalid',
  })))
}

function getCaretOffset(root: HTMLElement): number {
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0 || !root.contains(selection.focusNode)) {
    return root.textContent?.length ?? 0
  }
  const range = document.createRange()
  range.selectNodeContents(root)
  range.setEnd(selection.focusNode!, selection.focusOffset)
  return range.toString().length
}

function setCodeSelectionOffsets(root: HTMLElement, anchorOffset: number, focusOffset: number): void {
  const pointAt = (offset: number): { node: globalThis.Node; offset: number } => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
    let remaining = Math.max(0, offset)
    let textNode = walker.nextNode()
    while (textNode) {
      const length = textNode.textContent?.length ?? 0
      if (remaining <= length) return { node: textNode, offset: remaining }
      remaining -= length
      textNode = walker.nextNode()
    }
    return { node: root, offset: root.childNodes.length }
  }
  const anchor = pointAt(anchorOffset)
  const focus = pointAt(focusOffset)
  const selection = window.getSelection()
  if (!selection) return
  // 方向必须保留：高亮刷新后回填选区时，反选（focus 在前）不能被规范化成从左到右。
  if (typeof selection.setBaseAndExtent === 'function') {
    selection.setBaseAndExtent(anchor.node, anchor.offset, focus.node, focus.offset)
  } else {
    const range = document.createRange()
    const [from, to] = anchorOffset <= focusOffset ? [anchor, focus] : [focus, anchor]
    range.setStart(from.node, from.offset)
    range.setEnd(to.node, to.offset)
    selection.removeAllRanges()
    selection.addRange(range)
  }
}

function getCodeSelectionOffsets(root: HTMLElement): { from: number; to: number; anchor: number; focus: number } {
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0
    || !root.contains(selection.anchorNode) || !root.contains(selection.focusNode)) {
    const offset = root.textContent?.length ?? 0
    return { from: offset, to: offset, anchor: offset, focus: offset }
  }

  const range = document.createRange()
  range.selectNodeContents(root)
  range.setEnd(selection.anchorNode!, selection.anchorOffset)
  const anchor = range.toString().length
  range.setEnd(selection.focusNode!, selection.focusOffset)
  const focus = range.toString().length
  return { from: Math.min(anchor, focus), to: Math.max(anchor, focus), anchor, focus }
}

function setCaretOffset(root: HTMLElement, offset: number): void {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  let remaining = Math.max(0, offset)
  let textNode = walker.nextNode()
  while (textNode) {
    const length = textNode.textContent?.length ?? 0
    if (remaining <= length) {
      const range = document.createRange()
      range.setStart(textNode, remaining)
      range.collapse(true)
      const selection = window.getSelection()
      selection?.removeAllRanges()
      selection?.addRange(range)
      return
    }
    remaining -= length
    textNode = walker.nextNode()
  }
  const range = document.createRange()
  range.selectNodeContents(root)
  range.collapse(false)
  const selection = window.getSelection()
  selection?.removeAllRanges()
  selection?.addRange(range)
}

function renderEditableCodeHighlight(
  element: HTMLElement,
  source: string,
  language: string,
  caretOffset?: number,
): void {
  if (!codeHighlightVisible) {
    element.textContent = source
    if (caretOffset !== undefined) setCaretOffset(element, caretOffset)
    return
  }
  const fragment = document.createDocumentFragment()
  let position = 0
  for (const token of highlightCode(source, language)) {
    if (token.from < position) continue
    if (token.from > position) fragment.append(document.createTextNode(source.slice(position, token.from)))
    const span = document.createElement('span')
    span.className = token.className
    span.textContent = source.slice(token.from, token.to)
    fragment.append(span)
    position = token.to
  }
  if (position < source.length) fragment.append(document.createTextNode(source.slice(position)))
  element.replaceChildren(fragment)
  if (caretOffset !== undefined) setCaretOffset(element, caretOffset)
}

function removeOverlappingHighlightTokens(tokens: CodeHighlightToken[]): CodeHighlightToken[] {
  const result: CodeHighlightToken[] = []
  for (const token of tokens.sort((a, b) => a.from - b.from || b.to - a.to)) {
    if (result.some(existing => token.from < existing.to && token.to > existing.from)) continue
    result.push(token)
  }
  return result
}

function getCodeHighlightRules(language: string): { pattern: RegExp; className: string }[] | null {
  const string = { pattern: /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`/g, className: 'ml-code-string' }
  const number = { pattern: /\b(?:0x[\da-f]+|\d+(?:\.\d+)?)\b/gi, className: 'ml-code-number' }
  const comment = { pattern: /\/\/.*|\/\*[\s\S]*?\*\//g, className: 'ml-code-comment' }
  const hashComment = { pattern: /#.*/g, className: 'ml-code-comment' }
  const keyword = (words: string) => ({ pattern: new RegExp(`\\b(?:${words})\\b`, 'g'), className: 'ml-code-keyword' })
  const type = (words: string) => ({ pattern: new RegExp(`\\b(?:${words})\\b`, 'g'), className: 'ml-code-type' })
  const fn = { pattern: /\b([A-Za-z_$][\w$]*)\s*(?=\()/g, className: 'ml-code-function' }

  if (['javascript', 'typescript'].includes(language)) {
    return [comment, string, keyword('as|async|await|break|case|catch|class|const|continue|default|delete|do|else|export|extends|finally|for|from|function|get|if|import|in|instanceof|interface|let|new|of|return|set|static|super|switch|this|throw|try|type|typeof|var|void|while|yield'), type('boolean|number|string|unknown|never|any|object|Record|Promise|Array'), number, fn]
  }
  if (language === 'python') {
    return [hashComment, string, keyword('and|as|assert|async|await|break|case|class|continue|def|del|elif|else|except|False|finally|for|from|global|if|import|in|is|lambda|match|None|nonlocal|not|or|pass|raise|return|True|try|while|with|yield'), number, fn]
  }
  if (['c', 'cpp', 'csharp', 'java', 'go', 'rust', 'php', 'objectivec'].includes(language)) {
    return [comment, string, keyword('abstract|as|async|await|break|case|catch|class|const|continue|default|defer|do|else|enum|extends|false|finally|fn|for|foreach|func|if|implements|import|in|interface|match|namespace|new|null|package|private|protected|public|return|static|struct|switch|this|throw|trait|true|try|using|var|void|while'), type('bool|boolean|byte|char|decimal|double|float|int|long|short|string|uint|ulong|usize|i32|i64|u32|u64|String|Task'), number, fn]
  }
  if (language === 'swift') {
    return [comment, string, keyword('actor|as|async|await|break|case|catch|class|continue|default|defer|deinit|do|else|enum|extension|fallthrough|false|for|func|guard|if|import|in|init|inout|is|let|nil|open|private|protocol|public|repeat|return|self|static|struct|subscript|super|switch|throw|throws|true|try|typealias|where|while|willSet|didSet'), type('Any|Bool|Character|Double|Float|Int|String|UInt'), number, fn]
  }
  if (language === 'kotlin') {
    return [comment, string, keyword('abstract|as|break|by|catch|class|companion|const|constructor|continue|crossinline|data|do|else|enum|external|false|final|finally|for|fun|if|import|in|infix|init|inline|inner|interface|internal|is|lateinit|lazy|null|object|open|operator|out|override|package|private|protected|public|reified|return|sealed|super|suspend|this|throw|true|try|val|var|vararg|when|where|while'), type('Any|Boolean|Byte|Char|Double|Float|Int|List|Long|Map|Short|String'), number, fn]
  }
  if (language === 'ruby') {
    return [
      hashComment,
      string,
      { pattern: /:[A-Za-z_][\w!?]*/g, className: 'ml-code-string' },
      keyword('BEGIN|END|alias|and|begin|break|case|class|def|defined?|do|else|elsif|end|ensure|false|for|if|in|module|next|nil|not|or|redo|rescue|retry|return|self|super|then|true|undef|unless|until|when|while|yield'),
      { pattern: /@[A-Za-z_]\w*|@@[A-Za-z_]\w*|\$[A-Za-z_]\w*/g, className: 'ml-code-property' },
      number,
      fn,
    ]
  }
  if (language === 'r') {
    return [
      hashComment,
      string,
      { pattern: /<-|->/g, className: 'ml-code-operator' },
      keyword('break|else|for|function|if|in|Inf|library|NA|NaN|next|NULL|repeat|return|TRUE|FALSE|while'),
      number,
      fn,
    ]
  }
  if (['json'].includes(language)) {
    return [{ pattern: /"(?:\\.|[^"\\])*"\s*(?=:)/g, className: 'ml-code-property' }, string, number, keyword('true|false|null')]
  }
  if (['css', 'scss', 'less'].includes(language)) {
    return [comment, { pattern: /#[\da-f]{3,8}\b/gi, className: 'ml-code-number' }, string, { pattern: /[.#]?[A-Za-z_-][\w-]*(?=\s*:)/g, className: 'ml-code-property' }, keyword('important|inherit|initial|unset|revert|none|block|inline|flex|grid|absolute|relative|fixed|sticky')]
  }
  if (language === 'markup') {
    return [comment, { pattern: /<\/?[A-Za-z][\w:-]*/g, className: 'ml-code-keyword' }, { pattern: /\s([A-Za-z_:][\w:.-]*)(?==)/g, className: 'ml-code-property' }, string]
  }
  if (['sql'].includes(language)) {
    return [
      { pattern: /--.*|\/\*[\s\S]*?\*\//g, className: 'ml-code-comment' },
      string,
      { pattern: /\b(?:ADD|ALTER|AND|AS|ASC|BY|CREATE|DELETE|DESC|DISTINCT|DROP|FROM|GROUP|HAVING|IN|INSERT|INTO|IS|JOIN|KEY|LEFT|LIKE|LIMIT|NOT|NULL|ON|OR|ORDER|PRIMARY|RIGHT|SELECT|SET|TABLE|UPDATE|VALUES|WHERE)\b/gi, className: 'ml-code-keyword' },
      number,
    ]
  }
  if (['shell', 'powershell'].includes(language)) {
    return [hashComment, string, { pattern: /\b(?:cd|cp|curl|echo|git|grep|ls|mkdir|mv|npm|pnpm|rm|sed|ssh|sudo|tar|where|dotnet)\b/g, className: 'ml-code-keyword' }, { pattern: /--?[\w-]+/g, className: 'ml-code-property' }, number]
  }
  if (language === 'markdown') {
    return [{ pattern: /^#{1,6}.*/gm, className: 'ml-code-keyword' }, { pattern: /`[^`]+`/g, className: 'ml-code-string' }, { pattern: /\[[^\]]+\]\([^)]+\)/g, className: 'ml-code-function' }]
  }
  if (language === 'mermaid') {
    return [
      { pattern: /%%.*$/gm, className: 'ml-code-comment' },
      { pattern: /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g, className: 'ml-code-string' },
      { pattern: /\b(?:flowchart|graph|sequenceDiagram|classDiagram|stateDiagram(?:-v2)?|erDiagram|journey|gantt|pie|gitGraph|mindmap|timeline|quadrantChart|xychart-beta|sankey-beta|block-beta|architecture-beta)\b/g, className: 'ml-code-keyword' },
      { pattern: /\b(?:direction|subgraph|end|participant|actor|note|over|loop|alt|else|opt|par|and|rect|class|classDef|style|click|link|linkStyle|title|section|dateFormat|axisFormat|todayMarker|accTitle|accDescr)\b/g, className: 'ml-code-type' },
      { pattern: /\b\d+(?:\.\d+)?\b/g, className: 'ml-code-number' },
      { pattern: /(?:-->>|->>|-->|---|-.->|==>|===|~~~|--|->|\+\+|--)/g, className: 'ml-code-operator' },
    ]
  }
  if (language === 'latex') {
    return [
      { pattern: /%.*/g, className: 'ml-code-comment' },
      { pattern: /\\[A-Za-z@]+|\\./g, className: 'ml-code-keyword' },
      { pattern: /\b\d+(?:\.\d+)?\b/g, className: 'ml-code-number' },
      { pattern: /[&_^=+\-*/]/g, className: 'ml-code-operator' },
    ]
  }
  if (language === 'yaml') {
    return [
      { pattern: /#.*/g, className: 'ml-code-comment' },
      { pattern: /"(?:\\.|[^"\\])*"|'(?:''|[^'])*'/g, className: 'ml-code-string' },
      { pattern: /^\s*([A-Za-z0-9_.-]+)(?=\s*:)/gm, className: 'ml-code-property' },
      { pattern: /\b(?:true|false|null|yes|no|on|off)\b/gi, className: 'ml-code-keyword' },
      { pattern: /\b[-+]?\d+(?:\.\d+)?\b/g, className: 'ml-code-number' },
      { pattern: /^\s*(-)(?=\s+)/gm, className: 'ml-code-operator' },
    ]
  }
  if (language === 'toml') {
    return [
      { pattern: /#.*$/gm, className: 'ml-code-comment' },
      { pattern: /"""[\s\S]*?"""|'''[\s\S]*?'''|"(?:\\.|[^"\\])*"|'(?:[^'])*'/g, className: 'ml-code-string' },
      { pattern: /^\s*\[[A-Za-z0-9_.-]+\]\s*$/gm, className: 'ml-code-keyword' },
      { pattern: /^\s*[A-Za-z0-9_.-]+(?=\s*=)/gm, className: 'ml-code-property' },
      { pattern: /\b(?:true|false)\b/g, className: 'ml-code-keyword' },
      { pattern: /\b[-+]?(?:\d+(?:\.\d+)*|\d+\.\d+)(?:_?\d)*\b/g, className: 'ml-code-number' },
    ]
  }
  if (['verilog', 'systemverilog'].includes(language)) {
    return [
      { pattern: /\/\/.*|\/\*[\s\S]*?\*\//g, className: 'ml-code-comment' },
      string,
      {
        pattern: /\b(?:always|always_comb|always_ff|assign|begin|bit|case|default|else|end|endcase|endgenerate|endmodule|generate|input|interface|logic|module|negedge|output|parameter|posedge|reg|return|struct|typedef|wire|while)\b/g,
        className: 'ml-code-keyword',
      },
      { pattern: /\b(?:logic|reg|wire)\s*(?:\[[^\]]+\])?\s*(?=[A-Za-z_])/g, className: 'ml-code-type' },
      number,
    ]
  }
  if (language === 'ini') {
    return [
      { pattern: /^[;#].*$/gm, className: 'ml-code-comment' },
      { pattern: /^\s*\[[^\]]+\]\s*$/gm, className: 'ml-code-keyword' },
      { pattern: /^\s*[^=\n]+(?=\s*=)/gm, className: 'ml-code-property' },
      { pattern: /\b(?:true|false|yes|no|on|off)\b/gi, className: 'ml-code-keyword' },
      number,
    ]
  }
  if (language === 'diff') {
    return [
      { pattern: /^diff .*|^index .*|^--- .*|^\+\+\+ .*/gm, className: 'ml-code-comment' },
      { pattern: /^@@.*@@$/gm, className: 'ml-code-keyword' },
      { pattern: /^\+[^\n]*/gm, className: 'ml-code-string' },
      { pattern: /^-[^\n]*/gm, className: 'ml-code-operator' },
    ]
  }
  return null
}

const editorExtensions = [
  MarkdownFrontMatter,
  MarkdownShortcuts,
  ContinuousInlineInput,
  MarkdownEmoji,
  CjkAutoSpacing,
  TypographyProjection,
  MarkdownHighlight,
  MarkdownAlert,
  EmptyBlockEnter,
  StarterKit.configure({
    bold: false,
    italic: false,
    underline: false,
    codeBlock: false,
    code: false,
    listItem: false,
    link: false,
    paragraph: false,
    orderedList: false,
  }),
  MarkdownBold,
  Code.extend({ keepOnSplit: false }),
  MarkdownItalic,
  MarkdownUnderline,
  MarkdownCodeBlock,
  MarkdownListItem,
  MarkLeafParagraph,
  Link.configure({
    openOnClick: false,
    autolink: false,
  }),
  MarkLeafImage.configure({
    allowBase64: false,
  }),
  MarkLeafTable.configure({
    resizable: false,
  }),
  TableLayoutInteraction,
  TableCellSelectionLock,
  FootnoteReference,
  LayoutTableRow,
  TableHeader,
  TableCell,
  FootnoteDefinitionDecorations,
  Caption,
  CodeBlockSpellcheck,
  CodeBlockControls,
  CodeFormattingShortcuts,
  MermaidCodeBlockControls,
  CodeBlockHighlight,
  ExpandedSourceEditor,
  OrderedListMarkdown,
  TaskListMarkdown,
  TaskItem.configure({ nested: true }),
  Markdown.configure({
    markedOptions: {
      gfm: true,
      breaks: false,
    },
  }),
  FindHighlight,
  VisualIndent,
  BlockHandle,
  EditorFocusMode,
  FormatPreview,
  MathInline,
  MathBlock,
  Mermaid,
]

export type EditorCreationOptions = {
  allowTableColumnResize?: boolean
  themedVisualSelection?: boolean
  codeHighlightVisible?: boolean
  handlePaste?: (event: ClipboardEvent) => boolean
  // Text-document hosts own undo/redo; native hosts retain Tiptap history.
  externalHistory?: boolean
  sourceContextMenu?: (point: { clientX: number; clientY: number }) => void
  /**
   * 展开的公式/图表源码区内发生 DOM 选区变化时回调。源码区是纯 contenteditable,
   * 选区不经过 ProseMirror,触屏宿主据此上报选区矩形以显示选择工具条。
   */
  sourceSelectionChange?: (selection: { rect: { x: number; y: number; w: number; h: number } | null; hasSelection: boolean }) => void
  /** 可视化模式拼写检查（默认开启；Android WebView 红线干扰编辑，宿主可关）。 */
  spellCheck?: boolean
}

const sourceContextMenus = new WeakMap<Editor, NonNullable<EditorCreationOptions['sourceContextMenu']>>()
const sourceSelectionHandlers = new WeakMap<Editor, NonNullable<EditorCreationOptions['sourceSelectionChange']>>()

export function createEditor(
  element: HTMLElement,
  content = '',
  readOnly = false,
  options: EditorCreationOptions = {},
): Editor {
  // Apply the host's initial preference before creating the document view.
  // Enabling it afterwards rebuilds decorations across the whole document.
  codeHighlightVisible = options.codeHighlightVisible ?? codeHighlightVisible
  // 触屏焦点守卫（Android）：任务勾选/代码控件等组件点击不弹软键盘。
  const isAndroidHost = document.documentElement.classList.contains('markleaf-host-android')
  let focusSuppressDeadline = 0
  const extensions = editorExtensions.map(extension => {
    if (extension.name === 'starterKit') {
      return extension.configure({
        trailingNode: { notAfter: ['codeBlock'] },
        ...(options.externalHistory ? { undoRedo: false } : {}),
      })
    }
    return extension
  })
  const editor = new Editor({
    element,
    enableInputRules: flattenExtensions(extensions)
      .filter(extension => !continuousInlineMarkNames.has(extension.name))
      .map(extension => extension.name),
    extensions: options.themedVisualSelection
      ? [...extensions, ThemedSelection]
      : extensions,
    content: protectFootnoteDefinitionsForVisualMarkdown(normalizeDisplayMathAfterList(content)),
    contentType: 'markdown',
    autofocus: false,
    editable: !readOnly,
    editorProps: {
      attributes: {
        class: 'markleaf-document',
        spellcheck: options.spellCheck === false ? 'false' : 'true',
      },
      handleDOMEvents: {
        mousedown: (view, event) => {
          if (event.button !== 0) return false
          const target = event.target
          const element = target instanceof Element
            ? target
            : target instanceof globalThis.Node ? target.parentElement : null
          const cell = element?.closest('td,th')
          if (!cell || !view.dom.contains(cell)) return false
          if (tableEditingKey.getState(view.state) == null) return false
          // A missed table-plugin mouseup can leave its drag anchor armed.
          // Reset it before the next press so the table plugin starts a fresh
          // drag from the newly clicked cell.
          view.dispatch(view.state.tr
            .setMeta(tableEditingKey, -1)
            .setMeta('addToHistory', false))
          return false
        },
        pointerdown: (_view, event) => {
          // 触屏软键盘守卫：整篇文档共用一个 contenteditable 根，点任何非编辑
          // 组件（任务勾选、代码块控件、mermaid 重绘）Chromium 都会把焦点落回
          // 根并请求弹出软键盘。取消这些组件的 pointerdown 默认行为（不阻断
          // 随后的 click，命令照常执行）。
          const target = event.target
          const element = target instanceof Element ? target : null
          if (!element) return false
          if (
            element.closest('li[data-checked] > label') ||
            element.closest('.markleaf-code-block-controls') ||
            element.closest('.markleaf-mermaid-render-button')
          ) {
            focusSuppressDeadline = Date.now() + 500
            event.preventDefault()
          }
          return false
        },
        pointerup: (view, event) => {
          // 任务勾选：pointerdown 已被取消（防焦点/键盘）。Chromium 会连带
          // 抑制 click，但 pointerup 不受影响，这里接管切换。
          const target = event.target
          if (!(target instanceof Element)) return false
          const wrapper = target.closest('li[data-checked] > label')
          if (!wrapper || !editor.isEditable) return false
          event.preventDefault()
          const item = wrapper.closest('li[data-checked]')
          if (!item || !view.dom.contains(item)) return true
          const $pos = view.state.doc.resolve(view.posAtDOM(item, 0))
          for (let depth = $pos.depth; depth > 0; depth -= 1) {
            const node = $pos.node(depth)
            if (node.type.name !== 'taskItem') continue
            view.dispatch(view.state.tr.setNodeMarkup($pos.before(depth), undefined, {
              ...node.attrs,
              checked: !node.attrs.checked,
            }))
            break
          }
          return true
        },
        click: (_view, event) => {
          // 真实点击：勾选已在 pointerup 完成，这里仅取消原生 checkbox 的
          // click 激活（其 change 链会显式 focus 弹键盘，并把状态改回去）。
          // 合成事件（测试/无障碍）放行，走原生 change 链。
          const target = event.target
          if (
            target instanceof Element && target.closest('li[data-checked] > label')
            && editor.isEditable && event.isTrusted
          ) {
            event.preventDefault()
            return true
          }
          return false
        },
        focus: (_view, event) => {
          // 任务勾选的 toggle 链会显式 chain().focus()，pointerdown 拦不住；
          // 守卫窗口内的焦点直接放弃，对齐桌面“点勾选不弹键盘”的直觉。
          if (isAndroidHost && Date.now() < focusSuppressDeadline) {
            (event.target as HTMLElement | null)?.blur?.()
          }
          return false
        },
        dragstart: (_view, event) => {
          if (editor.isEditable) return false
          event.dataTransfer?.clearData()
          event.preventDefault()
          return true
        },
      },
      // ProseMirror owns the editor's paste event pipeline. Handling custom
      // clipboard formats here guarantees that the callback runs before its
      // default HTML/text insertion and survives editor recreation.
      handlePaste: options.handlePaste
        ? (_view, event) => options.handlePaste?.(event) ?? false
        : undefined,
      transformPastedHTML: sanitizePastedHtml,
    },
  })
  if (options.allowTableColumnResize === false) setTableLayoutEnabled(editor, false)
  normalizeTableCaptions(editor)
  if (options.sourceContextMenu) sourceContextMenus.set(editor, options.sourceContextMenu)
  if (options.sourceSelectionChange) sourceSelectionHandlers.set(editor, options.sourceSelectionChange)
  if (hasListFormattingThatNeedsPreservation(content)) {
    originalListMarkdown.set(editor, { doc: editor.state.doc, markdown: content })
  }
  return editor
}

// A standalone display formula must be separated from preceding paragraph
// text by a blank line. This is especially important in list items: without
// that boundary Marked parses `\[` and `\]` as escaped literal brackets in
// the paragraph instead of giving the block tokenizer a chance to see them.


export function replaceEditorDocument(
  editor: Editor,
  element: HTMLElement,
  content: string,
  readOnly = false,
  options: EditorCreationOptions = {},
): Editor {
  editor.destroy()
  return createEditor(element, content, readOnly, options)
}

/** Apply a text host's external update without replacing the editor or its DOM.
 * The host must suppress its change callback while calling this function. */
export function updateEditorMarkdown(editor: Editor, content: string): void {
  const selection = editor.state.selection
  const source = protectFootnoteDefinitionsForVisualMarkdown(normalizeDisplayMathAfterList(content))
  const parsed = editor.markdown?.parse(source)
  if (parsed?.content?.length) {
    const next = editor.schema.nodeFromJSON(parsed)
    const before = editor.state.doc.content
    const from = before.findDiffStart(next.content)
    if (from !== null) {
      const end = before.findDiffEnd(next.content)!
      const overlap = Math.max(0, from - Math.min(end.a, end.b))
      const transaction = editor.state.tr.replace(from, end.a + overlap, next.slice(from, end.b + overlap))
      if (transaction.doc.eq(next)) editor.view.dispatch(transaction.setMeta('preventUpdate', true).setMeta('addToHistory', false))
      else editor.commands.setContent(source, { contentType: 'markdown', emitUpdate: false })
    }
  } else {
    editor.commands.setContent(source, { contentType: 'markdown', emitUpdate: false })
  }
  normalizeTableCaptions(editor)
  originalListMarkdown.delete(editor)
  if (hasListFormattingThatNeedsPreservation(content)) {
    originalListMarkdown.set(editor, { doc: editor.state.doc, markdown: content })
  }
  const size = editor.state.doc.content.size
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.between(
    editor.state.doc.resolve(Math.min(selection.from, size)),
    editor.state.doc.resolve(Math.min(selection.to, size)),
  )).setMeta('addToHistory', false))
}

/** Parse clipboard plain text through the same complete Markdown pipeline used
 * when source mode is switched back to visual mode, then replace the current
 * visual selection with the resulting ProseMirror content. */
export function pasteMarkdownText(editor: Editor, markdown: string): boolean {
  return pasteMarkdownTextWithResult(editor, markdown).success
}

export type MarkdownPasteOutcome = 'markdown' | 'normalized' | 'plainText' | 'failed'

export type MarkdownPasteResult = {
  success: boolean
  outcome: MarkdownPasteOutcome
  error?: string
}

/** Parse Markdown, repair combinations rejected by the editor schema, and
 * finally fall back to literal text so a valid clipboard payload is never
 * discarded merely because one Markdown construct is unsupported. */
export function pasteMarkdownTextWithResult(editor: Editor, markdown: string): MarkdownPasteResult {
  if (!markdown) return { success: false, outcome: 'failed', error: 'Clipboard text is empty' }
  if (selectionRequiresLiteralPaste(editor)) {
    return pasteMarkdownAsPlainText(editor, markdown)
  }
  const expanded = executeExpandedSourceCommand(editor, 'pasteText', markdown)
  if (expanded !== undefined) return { success: expanded, outcome: expanded ? 'plainText' : 'failed' }
  if (looksLikePastedSourceCode(markdown)) {
    return pastePastedSourceCode(editor, markdown)
  }

  try {
    // Keep pasted Markdown consistent with full-document loading. Without the
    // separator inserted here, a display formula immediately following a list
    // item can be parsed as invalid list-item content instead of a sibling
    // block after the list.
    const normalizedMarkdown = normalizeDisplayMathAfterList(markdown)
    const sourceChanged = normalizedMarkdown !== markdown
    const parsed = editor.markdown?.parse(normalizedMarkdown)
    if (!parsed) return pasteMarkdownAsPlainText(editor, markdown, 'Markdown parser returned no content')
    const normalized = normalizePastedMarkdownContent(editor, parsed)
    const documentNode = editor.schema.nodeFromJSON(normalized.content)
    documentNode.check()
    if (documentNode.content.size === 0) {
      return pasteMarkdownAsPlainText(editor, markdown, 'Markdown parser produced an empty document')
    }

    const success = editor.commands.insertContentAt(editor.state.selection, normalized.content, {
      applyInputRules: false,
      applyPasteRules: false,
      updateSelection: true,
    })
    if (success) {
      return { success: true, outcome: sourceChanged || normalized.changed ? 'normalized' : 'markdown' }
    }
    return pasteMarkdownAsPlainText(editor, markdown, 'Markdown insertion was rejected')
  } catch (error) {
    // Invalid parser output is handled by the lossless literal-text fallback.
    return pasteMarkdownAsPlainText(editor, markdown, summarizeMarkdownPasteError(error))
  }
}

/**
 * A source editor often places the copied code on the clipboard as plain text
 * (and sometimes as syntax-highlighted HTML whose text is identical). Parsing
 * that payload as Markdown splits it at headings, indentation and list-like
 * lines. Require several independent code signals before treating it as a
 * literal code block so ordinary Markdown paragraphs remain on the Markdown
 * path.
 */
function looksLikePastedSourceCode(value: string): boolean {
  const text = value.replace(/\r\n?/g, '\n').replace(/^\uFEFF/, '')
  const lines = text.split('\n')
  const nonEmpty = lines.filter(line => line.trim().length > 0)
  if (nonEmpty.length < 2 || /^\s*```/.test(nonEmpty[0] ?? '')) return false

  const codeKeyword = /^\s*(?:import\b|from\b.+\bimport\b|#include\b|(?:class|def|function|fn|func)\b|(?:const|let|var)\s+[A-Za-z_$][\w$]*\s*=|(?:if|for|while|switch|catch)\b.*[(:{]|return\b|public\s+(?:class|static)|private\s+(?:class|static)|using\s+\S+|package\s+\S+)/
  const assignmentOrCall = /\b[A-Za-z_$][\w$]*\s*=\s*[^=]|\b[A-Za-z_$][\w$]*\s*\([^\n]*\)\s*[{:]?/
  const structural = /[{}[\]();]|=>|::|\bself\.[A-Za-z_$][\w$]*/
  const indented = /^\s{2,}\S/
  const comments = /^\s*(?:\/\/|\/\*|\*\/|<!--)/

  let keywordLines = 0
  let syntaxLines = 0
  let commentLines = 0
  for (const line of nonEmpty) {
    if (codeKeyword.test(line)) keywordLines += 1
    if (assignmentOrCall.test(line) || structural.test(line) || indented.test(line)) syntaxLines += 1
    if (comments.test(line)) commentLines += 1
  }
  // Python comments begin with '#', but a single Markdown heading must not be
  // enough to force an otherwise ordinary paragraph into a code block.
  const hashCommentLines = nonEmpty.filter(line => /^\s*#\s+\S/.test(line)).length
  if (keywordLines >= 2) return true
  if (keywordLines >= 1 && syntaxLines >= 2) return true
  if ((commentLines > 0 || hashCommentLines > 0) && syntaxLines >= 1) return true
  if (syntaxLines >= 3 && (commentLines > 0 || hashCommentLines > 0)) return true
  return false
}

function pastePastedSourceCode(editor: Editor, value: string): MarkdownPasteResult {
  const codeBlock = editor.schema.nodes.codeBlock
  if (!codeBlock) return pasteMarkdownAsPlainText(editor, value, 'Code block schema is unavailable')
  const source = value.replace(/\r\n?/g, '\n').replace(/^\uFEFF/, '')
  try {
    const content = source.length > 0 ? editor.schema.text(source) : null
    const node = codeBlock.create(null, content)
    const transaction = editor.state.tr.replaceSelectionWith(node).scrollIntoView()
    editor.view.dispatch(transaction)
    return { success: true, outcome: 'normalized' }
  } catch {
    return pasteMarkdownAsPlainText(editor, value, 'Code block insertion was rejected')
  }
}

/** Insert a native clipboard payload once, retaining rich HTML when Markdown
 * parsing is not appropriate and supporting HTML-only clipboard providers. */
export function pasteClipboardContentWithResult(
  editor: Editor,
  plainText: string,
  html: string,
): { success: boolean; outcome: MarkdownPasteOutcome | 'formatted'; error?: string } {
  if (selectionRequiresLiteralPaste(editor)) {
    const literalText = plainText || (html
      ? htmlPlainText(new DOMParser().parseFromString(html, 'text/html').body)
      : '')
    if (!literalText) return { success: false, outcome: 'failed' }
    return pasteMarkdownAsPlainText(editor, literalText)
  }
  const expanded = executeExpandedSourceCommand(editor, plainText ? 'pasteText' : 'pasteHtml', plainText || html)
  if (expanded !== undefined) return { success: expanded, outcome: expanded ? 'plainText' : 'failed' }
  if (plainText) {
    if (shouldParsePastedTextAsMarkdown(editor, plainText, html)) {
      return pasteMarkdownTextWithResult(editor, plainText)
    }
    if (html) {
      return editor.view.pasteHTML(html)
        ? { success: true, outcome: 'formatted' }
        : { success: false, outcome: 'failed' }
    }
    return editor.view.pasteText(plainText)
      ? { success: true, outcome: 'plainText' }
      : { success: false, outcome: 'failed' }
  }
  if (html) {
    return editor.view.pasteHTML(html)
      ? { success: true, outcome: 'formatted' }
      : { success: false, outcome: 'failed' }
  }
  return { success: false, outcome: 'failed' }
}

function normalizePastedMarkdownContent(editor: Editor, value: any): { content: any; changed: boolean } {
  let changed = false
  const visit = (node: any, parentType?: NodeType): any => {
    if (!node || typeof node !== 'object') return node
    const result = { ...node }
    if (Array.isArray(node.marks)) {
      let legalMarks: readonly ProseMirrorMark[] = []
      for (const markJson of node.marks) {
        const mark = editor.schema.markFromJSON(markJson)
        legalMarks = mark.addToSet(legalMarks)
      }
      if (parentType) legalMarks = parentType.allowedMarks(legalMarks)
      result.marks = legalMarks.map(mark => mark.toJSON())
      if (JSON.stringify(result.marks) !== JSON.stringify(node.marks)) changed = true
    }
    const nodeType = typeof node.type === 'string' ? editor.schema.nodes[node.type] : undefined
    if (Array.isArray(node.content)) result.content = node.content.map((child: any) => visit(child, nodeType))
    return result
  }
  return { content: visit(value), changed }
}

function selectionRequiresLiteralPaste(editor: Editor): boolean {
  const { $from, $to } = editor.state.selection
  const sameParent = $from.parent === $to.parent
  return sameParent && (
    $from.parent.type.name === 'codeBlock'
    || $from.parent.type.name === 'frontMatter'
    || isFootnoteDefinitionBlock($from.parent)
    || editor.isActive('code')
  )
}

function summarizeMarkdownPasteError(error: unknown): string {
  const raw = error instanceof Error ? error.message : String(error)
  const singleLine = raw.replace(/\s+/g, ' ').trim()
  const invalidMarks = /^Invalid collection of marks for node ([^:]+):\s*([^<]+?)(?:\s|$)/i.exec(singleLine)
  if (invalidMarks) return `Invalid marks for ${invalidMarks[1]}: ${invalidMarks[2]}`
  const invalidNode = /^Invalid content for node(?: type)? ([^:<>\s]+).*$/i.exec(singleLine)
  if (invalidNode) return `Invalid content for node ${invalidNode[1]}`
  if (!singleLine) return 'Unknown Markdown parsing error'
  return singleLine.length <= 120 ? singleLine : `${singleLine.slice(0, 117)}...`
}

export function pasteMarkdownAsPlainText(editor: Editor, markdown: string, error?: string): MarkdownPasteResult {
  try {
    if (editor.view.pasteText(markdown)) return { success: true, outcome: 'plainText', error }
  } catch {
    // Continue with direct literal insertion when the paste parser rejects it.
  }

  try {
    // Some valid literal payloads are rejected by ProseMirror's paste parser
    // even though they can be inserted directly into the current text block.
    const transaction = editor.state.tr.insertText(
      markdown,
      editor.state.selection.from,
      editor.state.selection.to,
    )
    if (!transaction.docChanged) return { success: false, outcome: 'failed', error }
    editor.view.dispatch(transaction)
    return { success: true, outcome: 'plainText', error }
  } catch {
    return { success: false, outcome: 'failed', error }
  }
}

/** Decide whether clipboard text should use the Markdown parser instead of
 * ProseMirror's HTML-first paste path. Many source editors attach syntax-
 * highlighted HTML even when the copied payload is Markdown source, so the
 * mere presence of text/html does not make the content rich text. */
const richPasteSelector = [
  'a', 'img', 'table', 'ul', 'ol', 'li', 'blockquote',
  'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'hr',
  'strong', 'b', 'em', 'i', 'del', 's', 'u', 'figure', 'svg', 'math',
].join(',')

function normalizeClipboardText(value: string): string {
  return value
    .replace(/\r\n?/g, '\n')
    .replace(/\u00a0/g, ' ')
    .trimEnd()
}

function htmlPlainText(root: HTMLElement): string {
  const output: string[] = []
  const appendBreak = () => {
    if (output.length > 0 && output[output.length - 1] !== '\n') output.push('\n')
  }
  const visit = (node: globalThis.Node): void => {
    if (node.nodeType === globalThis.Node.TEXT_NODE) {
      output.push(node.textContent ?? '')
      return
    }
    if (!(node instanceof HTMLElement)) return
    const tag = node.tagName.toLowerCase()
    if (tag === 'br') {
      output.push('\n')
      return
    }
    const block = ['div', 'p', 'pre'].includes(tag)
    if (block) appendBreak()
    for (const child of Array.from(node.childNodes)) visit(child)
    if (block) appendBreak()
  }
  for (const child of Array.from(root.childNodes)) visit(child)
  return output.join('')
}

function parsedMarkdownHasStructure(editor: Editor, plainText: string): boolean {
  const parsed = editor.markdown?.parse(plainText)
  const hasStructure = (node: any): boolean => {
    if (Array.isArray(node?.marks) && node.marks.length > 0) return true
    if (typeof node?.type === 'string' && !['doc', 'paragraph', 'text'].includes(node.type)) return true
    return Array.isArray(node?.content) && node.content.some(hasStructure)
  }
  return Boolean(parsed && hasStructure(parsed))
}

/**
 * Choose Markdown only for plain clipboard text or text-equivalent source/plain
 * wrappers. Semantic HTML elements keep the rich HTML path even when their
 * accompanying plain text happens to contain valid Markdown punctuation.
 */
export function shouldParsePastedTextAsMarkdown(editor: Editor, plainText: string, html: string): boolean {
  if (!plainText) return false
  if (!html) return true

  const clipboardDocument = new DOMParser().parseFromString(html, 'text/html')
  if (clipboardDocument.body.querySelector(richPasteSelector)) return false
  if (normalizeClipboardText(htmlPlainText(clipboardDocument.body)) !== normalizeClipboardText(plainText)) {
    return false
  }
  if (clipboardDocument.body.querySelector('pre')) return true
  if (clipboardDocument.body.querySelector('code')) {
    return parsedMarkdownHasStructure(editor, plainText)
  }
  return true
}

export function setCodeHighlightVisible(editor: Editor, visible: boolean): void {
  if (codeHighlightVisible === visible) return
  codeHighlightVisible = visible
  // Display-only transactions must not cause StarterKit to append content.
  editor.view.dispatch(editor.state.tr.setMeta('skipTrailingNode', true))
}

export function getMarkdown(editor: Editor): string {
  const original = originalListMarkdown.get(editor)
  if (original && editor.state.doc.eq(original.doc)) {
    return original.markdown
  }
  const markdown = serializeWithLiteralMarkers(editor)
  // Formula payloads are opaque: protect complete delimiters before any
  // compatibility pass (emphasis conversion, literal escaping, entity
  // decoding) so no setting can modify characters inside a formula.
  const formulaParts: string[] = []
  const formulaPlaceholder = (value: string): string => {
    const index = formulaParts.push(value) - 1
    return `\u0000markleaf-formula-${index}\u0000`
  }
  const protectedMarkdown = markdown
    .replace(/\$\$[\s\S]*?\$\$/g, formulaPlaceholder)
    .replace(/(?<!\$)\$(?!\$)[\s\S]*?(?<!\$)\$(?!\$)/g, formulaPlaceholder)
  const stabilized = autoConvertUnsafeEmphasis
    ? stabilizeUnsafeEmphasisMarkdown(protectedMarkdown)
    : protectedMarkdown
  // Tiptap 会统一转义普通文本中的下划线。单词内部下划线并不构成强调边界，
  // 因此恢复这一种无歧义的字面形式；语法偏好本身由各 AST renderer 决定。
  const output = stabilized.replace(/([\p{L}\p{N}])\\_([\p{L}\p{N}])/gu, '$1_$2')
  const markerSafeOutput = escapeMarkdownLiteralSymbols
    ? output
    : removeMarkdownLiteralEscapes(output)
  const finalOutput = escapeLiteralSymbols ? markerSafeOutput : decodeLiteralSymbols(markerSafeOutput)
  return finalOutput.replace(/\u0000markleaf-formula-(\d+)\u0000/g, (_, index: string) => formulaParts[Number(index)] ?? '')
}

function removeMarkdownLiteralEscapes(markdown: string): string {
  const protectedParts: string[] = []
  const placeholder = (value: string): string => {
    const index = protectedParts.push(value) - 1
    return `\u0000markleaf-marker-protected-${index}\u0000`
  }

  // Only remove escapes from ordinary Markdown text. Code, formulas and
  // link destinations are syntax-owned regions and must remain byte-for-byte.
  const protectedMarkdown = markdown
    .replace(/(`{3,}|~{3,})[\s\S]*?\1/g, placeholder)
    .replace(/\]\([^\n]*\)/g, placeholder)
    .replace(/\$\$[\s\S]*?\$\$/g, placeholder)
    .replace(/(?<!\$)\$(?!\$)[\s\S]*?(?<!\$)\$(?!\$)/g, placeholder)
    // Only protect actual inline-code spans. Tiptap escapes literal backticks
    // in ordinary text as ``\` ``; those delimiters must remain eligible for
    // removal when this preference is disabled.
    .replace(/(?<!\\)(`+)([\s\S]*?)(?<!\\)\1/g, placeholder)

  // Keep this character class in sync with Tiptap's MarkdownManager
  // `escapeMarkdownSyntax()` implementation. When the preference is off,
  // remove escapes for every character that Tiptap adds them to in ordinary
  // text: backslash, backtick, asterisk, underscore, square brackets and
  // tilde, plus our custom highlight marker (=). Syntax-owned regions were replaced with placeholders above and
  // are restored unchanged afterwards.
  const unescaped = protectedMarkdown
    // Square brackets may acquire more than one slash while passing through
    // Markdown parsing and serialization. Remove the complete escape run so
    // the disabled preference never leaves a residual `\[` or `\]`.
    .replace(/\\+\[/g, '[')
    .replace(/\\+\]/g, ']')
    .replace(/\\\\/g, '\\')
    .replace(/\\`/g, '`')
    .replace(/\\\*/g, '*')
    .replace(/\\_/g, '_')
    .replace(/\\~/g, '~')
    .replace(/\\=/g, '=')
  return restoreProtectedMarkdownParts(
    unescaped,
    /\u0000markleaf-marker-protected-(\d+)\u0000/g,
    protectedParts,
  )
}

function decodeLiteralSymbols(markdown: string): string {
  const protectedParts: string[] = []
  const placeholder = (value: string): string => {
    const index = protectedParts.push(value) - 1
    return `\u0000markleaf-protected-${index}\u0000`
  }

  // Tiptap deliberately leaves code content untouched. Protect it before
  // decoding the entities generated for ordinary text, otherwise a literal
  // `&amp;` or `&lt;` inside code would be changed by this compatibility mode.
  const protectedMarkdown = markdown
    .replace(/(`{3,}|~{3,})[\s\S]*?\1/g, placeholder)
    .replace(/\]\([^\n]*\)/g, placeholder)
    // Formula source is Markdown syntax too. Keep literal symbols inside
    // all supported math delimiters untouched while decoding ordinary text.
    .replace(/\$\$[\s\S]*?\$\$/g, placeholder)
    .replace(/(?<!\$)\$(?!\$)[\s\S]*?(?<!\$)\$(?!\$)/g, placeholder)
    .replace(/\\\[[\s\S]*?\\\]/g, placeholder)
    .replace(/\\\([\s\S]*?\\\)/g, placeholder)
    .replace(/(`+)([\s\S]*?)\1/g, placeholder)

  const decoded = protectedMarkdown
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&')
  return restoreProtectedMarkdownParts(
    decoded,
    /\u0000markleaf-protected-(\d+)\u0000/g,
    protectedParts,
  )
}

function restoreProtectedMarkdownParts(
  markdown: string,
  placeholderPattern: RegExp,
  protectedParts: readonly string[],
): string {
  let restored = markdown
  for (let pass = 0; pass <= protectedParts.length; pass += 1) {
    let replaced = false
    const next = restored.replace(placeholderPattern, (_, index: string) => {
      replaced = true
      return protectedParts[Number(index)] ?? ''
    })
    restored = next
    if (!replaced) break
  }
  return restored
}

const originalListMarkdown = new WeakMap<Editor, { doc: any; markdown: string }>()

function hasListFormattingThatNeedsPreservation(markdown: string): boolean {
  const lines = markdown.split(/\r?\n/)
  let hasListItem = false
  let hasEmptyListItem = false
  let previousListType: 'bullet' | 'ordered' | 'task' | null = null
  let previousOrderedNumber: number | null = null

  for (const line of lines) {
    const match = /^(\s*)(?:(?:([-+*])\s+\[([ xX])\])|(\d+)[.)]|([-+*]))(?:[ \t]+|$)/.exec(line)
    if (!match) {
      if (hasListItem && line.trim() === '') return true
      previousListType = null
      previousOrderedNumber = null
      continue
    }

    hasListItem = true
    const isTask = match[2] !== undefined
    const orderedNumber = match[4] ? Number(match[4]) : null
    const listType = isTask ? 'task' : orderedNumber !== null ? 'ordered' : 'bullet'
    const markerEnd = match[0].length
    if (line.slice(markerEnd).trim() === '') hasEmptyListItem = true
    if (listType === 'ordered' && previousListType === 'ordered' && previousOrderedNumber !== null
      && orderedNumber !== previousOrderedNumber + 1) {
      return true
    }
    previousListType = listType
    previousOrderedNumber = orderedNumber
  }

  return hasEmptyListItem
}

let autoConvertUnsafeEmphasis = true
let exitBlockOnEmptyEnter = false
let useShiftEnterHardBreak = true
let markdownCodeFence: 'backtick' | 'tilde' = 'backtick'
let markdownEmphasisMarker: 'asterisk' | 'underscore' = 'asterisk'
let markdownBulletMarker: 'dash' | 'asterisk' | 'plus' = 'dash'
let escapeLiteralSymbols = false
let escapeMarkdownLiteralSymbols = true
let codeBlockSpellcheck = false

export function setAutoConvertUnsafeEmphasis(enabled: boolean): void {
  autoConvertUnsafeEmphasis = enabled
}

export type MarkdownEditingSettings = {
  exitBlockOnEmptyEnter?: boolean
  useShiftEnterHardBreak?: boolean
  codeFence?: 'backtick' | 'tilde'
  emphasisMarker?: 'asterisk' | 'underscore'
  bulletMarker?: 'dash' | 'asterisk' | 'plus'
  escapeLiteralSymbols?: boolean
  escapeMarkdownLiteralSymbols?: boolean
  codeBlockSpellcheck?: boolean
}

export function setMarkdownEditingSettings(settings: MarkdownEditingSettings): void {
  exitBlockOnEmptyEnter = settings.exitBlockOnEmptyEnter === true
  useShiftEnterHardBreak = settings.useShiftEnterHardBreak !== false
  markdownCodeFence = settings.codeFence === 'tilde' ? 'tilde' : 'backtick'
  setMermaidMarkdownCodeFence(markdownCodeFence)
  markdownEmphasisMarker = settings.emphasisMarker === 'underscore' ? 'underscore' : 'asterisk'
  markdownBulletMarker = settings.bulletMarker === 'asterisk'
    ? 'asterisk'
    : settings.bulletMarker === 'plus' ? 'plus' : 'dash'
  escapeLiteralSymbols = settings.escapeLiteralSymbols === true
  escapeMarkdownLiteralSymbols = settings.escapeMarkdownLiteralSymbols !== false
  codeBlockSpellcheck = settings.codeBlockSpellcheck === true
}

function getVisualCursorLineNumber(editor: Editor): number {
  const textBeforeCursor = editor.state.doc.textBetween(0, editor.state.selection.from, '\n', '\n')
  return textBeforeCursor.split('\n').length
}

export type VisualSelectionSnapshot = { from: number; to: number }

export type SourceModeJumpTarget =
  | { type: 'line'; line: number }
  | { type: 'tableEnd'; tableIndex: number }
  | { type: 'afterTable'; tableIndex: number; lineOffset: number }

export function captureVisualSelection(editor: Editor): VisualSelectionSnapshot {
  const { from, to } = editor.state.selection
  return { from, to }
}

export function restoreVisualSelection(editor: Editor, selection: VisualSelectionSnapshot | null, center = false): void {
  if (!selection) {
    editor.commands.focus()
    return
  }

  const from = Math.max(0, Math.min(selection.from, editor.state.doc.content.size))
  const to = Math.max(0, Math.min(selection.to, editor.state.doc.content.size))
  editor.commands.setTextSelection({ from, to })
  editor.commands.focus()
  if (center) {
    scrollEditorPositionIntoCenter(editor, from)
  } else {
    editor.view.dispatch(editor.state.tr.scrollIntoView())
  }
}

export function scrollToFootnoteDefinition(editor: Editor, label: string): boolean {
  const normalized = label.trim()
  if (!normalized) return false

  let targetPosition: number | null = null
  editor.state.doc.descendants((node, position) => {
    const footnote = parseFootnoteDefinitionText(node.textContent)
    if (node.type.name === 'paragraph'
      && footnote
      && footnote.label.trim() === normalized) {
      targetPosition = position
      return false
    }
    return true
  })

  if (targetPosition === null) return false
  const textPosition = Math.min(targetPosition + 1, editor.state.doc.content.size)
  editor.commands.setTextSelection(textPosition)
  editor.commands.focus()
  scrollBlockPositionIntoCenter(editor, targetPosition)
  setBlockHighlight(editor, targetPosition)
  return true
}

/// 查找脚注定义正文（用于悬停提示）；找不到返回 null。
export function findFootnoteDefinitionBody(editor: Editor, label: string): string | null {
  const normalized = label.trim()
  if (!normalized) return null

  let body: string | null = null
  editor.state.doc.descendants((node) => {
    if (node.type.name !== 'paragraph') return true
    const footnote = parseFootnoteDefinitionText(node.textContent)
    if (footnote && footnote.label.trim() === normalized) {
      body = footnote.body
      return false
    }
    return true
  })
  return body
}

export function getSourceModeJumpTarget(editor: Editor): SourceModeJumpTarget {
  const tableIndex = getSelectedTableIndex(editor)
  if (tableIndex !== null) return { type: 'tableEnd', tableIndex }
  const tableAnchor = getLastTableAnchorBeforeSelection(editor)
  if (tableAnchor) return tableAnchor
  return { type: 'line', line: getVisualCursorLineNumber(editor) }
}

function scrollEditorPositionIntoCenter(editor: Editor, position: number): void {
  const coords = editor.view.coordsAtPos(Math.max(0, Math.min(position, editor.state.doc.content.size)))
  const scrollingElement = document.scrollingElement ?? document.documentElement
  const currentTop = scrollingElement.scrollTop
  const viewportCenter = window.innerHeight / 2
  const positionCenter = (coords.top + coords.bottom) / 2
  scrollPageTo(Math.max(0, currentTop + positionCenter - viewportCenter))
}

function scrollBlockPositionIntoCenter(editor: Editor, position: number): void {
  const scroll = () => {
    const node = editor.view.nodeDOM(position)
    if (node instanceof HTMLElement) {
      node.scrollIntoView({ block: 'center', inline: 'nearest' })
      centerElementInAvailableScrollContainers(node)
      return
    }
    scrollEditorPositionIntoCenter(editor, position + 1)
  }
  scroll()
  window.requestAnimationFrame(scroll)
}

function centerElementInAvailableScrollContainers(element: HTMLElement): void {
  const rect = element.getBoundingClientRect()
  const elementCenter = (rect.top + rect.bottom) / 2
  const viewportDelta = elementCenter - window.innerHeight / 2
  if (Math.abs(viewportDelta) > 1) {
    const scrollingElement = document.scrollingElement ?? document.documentElement
    const currentTop = scrollingElement.scrollTop || document.body.scrollTop || document.documentElement.scrollTop
    scrollPageTo(Math.max(0, currentTop + viewportDelta))
  }

  const editorRoot = document.getElementById('editor')
  if (!editorRoot || editorRoot.scrollHeight <= editorRoot.clientHeight) return

  const rootRect = editorRoot.getBoundingClientRect()
  const rootDelta = elementCenter - (rootRect.top + rootRect.height / 2)
  if (Math.abs(rootDelta) > 1) {
    editorRoot.scrollTop = Math.max(0, editorRoot.scrollTop + rootDelta)
  }
}

function getSelectedTableIndex(editor: Editor): number | null {
  const $from = editor.state.doc.resolve(editor.state.selection.from)
  let tablePosition: number | null = null
  for (let depth = $from.depth; depth >= 1; depth -= 1) {
    if ($from.node(depth).type.name === 'table') {
      tablePosition = $from.before(depth)
      break
    }
  }
  if (tablePosition === null) return null

  let index = 0
  let selectedIndex: number | null = null
  editor.state.doc.descendants((node, position) => {
    if (node.type.name !== 'table') return
    if (position === tablePosition) {
      selectedIndex = index
      return false
    }
    index += 1
  })
  return selectedIndex
}

function getLastTableAnchorBeforeSelection(editor: Editor): SourceModeJumpTarget | null {
  const cursor = editor.state.selection.from
  let tableIndex = 0
  let lastTableIndex = -1
  let lastTableEndPosition = 0

  editor.state.doc.forEach((node, offset) => {
    const position = offset
    const end = position + node.nodeSize
    if (cursor <= end) {
      return false
    }

    if (node.type.name === 'table') {
      lastTableIndex = tableIndex
      lastTableEndPosition = end
      tableIndex += 1
    }
    return true
  })

  if (lastTableIndex < 0) return null
  return {
    type: 'afterTable',
    tableIndex: lastTableIndex,
    lineOffset: countVisualLinesBetweenPositions(editor, lastTableEndPosition, cursor),
  }
}

function countVisualLinesBetweenPositions(editor: Editor, from: number, to: number): number {
  const start = Math.max(0, Math.min(from, editor.state.doc.content.size))
  const end = Math.max(start, Math.min(to, editor.state.doc.content.size))
  let count = 0

  editor.state.doc.nodesBetween(start, end, (node, position) => {
    if (node.type.name === 'table') return false
    if (node.type.name === 'horizontalRule') {
      count += 1
      return false
    }
    if (!node.isTextblock) return

    const fromInNode = Math.max(0, start - position - 1)
    const toInNode = Math.min(node.content.size, end - position - 1)
    if (toInNode < fromInNode) return false

    const text = node.textBetween(fromInNode, toInNode, '\n', '\n')
    if (node.type.name === 'codeBlock') {
      count += text.split('\n').length
    } else {
      count += text.split('\n').filter(line => line.trim().length > 0).length
    }
    return false
  })

  return count
}

function stabilizeUnsafeEmphasisMarkdown(markdown: string): string {
  const emphasisRanges = collectParsedEmphasisRanges(markdown)
  // 按行识别围栏，只有行首（可带 0–3 空格）的 ``` / ~~~ 才是真正的代码围栏。
  // 旧的正则分割会被行内文本里的 ``` 干扰（例如 “` ```mermaid `” 说明文字），
  // 导致围栏内容被当成内联 Markdown 处理，把 mermaid 源码里的 `[*]` 误判为斜体、
  // `-->` 误转义成 `--&gt;`，最终 mermaid 渲染语法错误。
  const lines = markdown.split('\n')
  const parts: string[] = []
  let inline: string[] = []
  let fence: string[] = []
  let fenceMarker: string | null = null

  const flushInline = (): void => {
    if (inline.length > 0) {
      parts.push(inline.join('\n'))
      inline = []
    }
  }
  const flushFence = (): void => {
    if (fence.length > 0) {
      parts.push(fence.join('\n'))
      fence = []
    }
  }

  for (const line of lines) {
    const open = /^ {0,3}(`{3,}|~{3,})/.exec(line)
    if (fenceMarker) {
      fence.push(line)
      const close = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line)
      if (close && (close[1]?.length ?? 0) >= fenceMarker.length) {
        fenceMarker = null
        flushFence()
      }
    } else if (open) {
      flushInline()
      fenceMarker = open[1] ?? null
      fence.push(line)
    } else {
      inline.push(line)
    }
  }
  flushInline()
  flushFence()

  let partOffset = 0
  return parts
    .map(part => {
      const stabilized = isFencedCodeBlock(part)
        ? part
        : stabilizeUnsafeEmphasisInInlineMarkdown(part, partOffset, emphasisRanges)
      partOffset += part.length + 1
      return stabilized
    })
    .join('\n')
}

type ParsedEmphasisRange = {
  from: number
  to: number
  kind: 'strong' | 'em'
}

function collectParsedEmphasisRanges(markdown: string): ParsedEmphasisRange[] {
  const ranges: ParsedEmphasisRange[] = []
  collectParsedEmphasisRangesFromText(markdown, 0, ranges)

  // CodeMirror's base Markdown parser treats a footnote definition as a
  // LinkReference and therefore does not parse inline formatting in its body.
  // Parse that body separately, then map the syntax-tree ranges back to the
  // complete serialized Markdown document.
  let lineStart = 0
  for (const line of markdown.split('\n')) {
    const definition = /^ {0,3}\[\^[^\]\r\n]+\]:[ \t]*/.exec(line)
    if (definition) {
      const bodyOffset = definition[0].length
      collectParsedEmphasisRangesFromText(line.slice(bodyOffset), lineStart + bodyOffset, ranges)
    }
    lineStart += line.length + 1
  }

  return ranges
}

function collectParsedEmphasisRangesFromText(
  markdown: string,
  offset: number,
  ranges: ParsedEmphasisRange[],
): void {
  const state = CodeMirrorEditorState.create({ doc: markdown, extensions: [codeMirrorMarkdown()] })
  syntaxTree(state).iterate({
    enter(node) {
      if (node.name === 'StrongEmphasis') {
        ranges.push({ from: offset + node.from, to: offset + node.to, kind: 'strong' })
      } else if (node.name === 'Emphasis') {
        ranges.push({ from: offset + node.from, to: offset + node.to, kind: 'em' })
      }
    },
  })
}

function stabilizeUnsafeEmphasisInInlineMarkdown(
  markdown: string,
  markdownOffset: number,
  emphasisRanges: readonly ParsedEmphasisRange[],
): string {
  let result = ''
  let index = 0
  while (index < markdown.length) {
    const parsedEmphasis = findParsedEmphasisStartingAt(
      emphasisRanges,
      markdownOffset + index,
      markdownOffset + markdown.length,
    )
    if (parsedEmphasis) {
      const end = parsedEmphasis.to - markdownOffset
      result += markdown.slice(index, end)
      index = end
      continue
    }

    const codeSpan = readCodeSpan(markdown, index)
    if (codeSpan) {
      result += codeSpan
      index += codeSpan.length
      continue
    }

    const linkDestination = readLinkDestination(markdown, index)
    if (linkDestination) {
      result += linkDestination
      index += linkDestination.length
      continue
    }

    const boldItalic = readPotentialBoldItalicEmphasis(markdown, index, markdownOffset, emphasisRanges)
    if (boldItalic) {
      result += boldItalic.text
      index = boldItalic.end
      continue
    }

    const strong = readPotentialEmphasis(markdown, index, '**', 'strong', markdownOffset, emphasisRanges)
    if (strong) {
      result += strong.text
      index = strong.end
      continue
    }

    const italic = readPotentialEmphasis(markdown, index, '*', 'em', markdownOffset, emphasisRanges)
    if (italic) {
      result += italic.text
      index = italic.end
      continue
    }

    result += markdown[index]
    index += 1
  }
  return result
}

function findParsedEmphasisStartingAt(
  ranges: readonly ParsedEmphasisRange[],
  from: number,
  partEnd: number,
): ParsedEmphasisRange | null {
  let match: ParsedEmphasisRange | null = null
  for (const range of ranges) {
    if (range.from !== from || range.to > partEnd) continue
    if (!match || range.to > match.to) match = range
  }
  return match
}

function readLinkDestination(markdown: string, start: number): string | null {
  if (markdown[start] !== '(' || isEscaped(markdown, start)) return null
  const previous = previousCodePoint(markdown, start)
  if (previous !== ']') return null
  const end = findClosingLinkDestination(markdown, start + 1)
  return end >= 0 ? markdown.slice(start, end + 1) : null
}

function findClosingLinkDestination(markdown: string, start: number): number {
  let quote: '"' | '\'' | null = null
  let parenDepth = 0
  for (let index = start; index < markdown.length; index += 1) {
    const character = markdown[index]
    if (isEscaped(markdown, index)) continue
    if (quote) {
      if (character === quote) quote = null
      continue
    }
    if (character === '"' || character === '\'') {
      quote = character
      continue
    }
    if (character === '(') {
      parenDepth += 1
      continue
    }
    if (character === ')') {
      if (parenDepth === 0) return index
      parenDepth -= 1
    }
  }
  return -1
}

function isFencedCodeBlock(markdown: string): boolean {
  return /^ {0,3}(```|~~~)/.test(markdown)
}

function readCodeSpan(markdown: string, start: number): string | null {
  if (markdown[start] !== '`' || isEscaped(markdown, start)) return null
  let tickCount = 1
  while (markdown[start + tickCount] === '`') tickCount += 1
  const fence = '`'.repeat(tickCount)
  const end = markdown.indexOf(fence, start + tickCount)
  return end >= 0 ? markdown.slice(start, end + tickCount) : null
}

function readPotentialEmphasis(
  markdown: string,
  start: number,
  marker: '*' | '**',
  tag: 'em' | 'strong',
  markdownOffset: number,
  emphasisRanges: readonly ParsedEmphasisRange[],
): { text: string; end: number } | null {
  if (!markdown.startsWith(marker, start) || isEscaped(markdown, start)) return null
  if (marker === '*' && isAsteriskListMarker(markdown, start)) return null
  if (marker === '*' && markdown.startsWith('**', start)) return null
  if (marker === '**' && markdown.startsWith('***', start)) return null
  const contentStart = start + marker.length
  const close = findClosingEmphasisMarker(markdown, contentStart, marker)
  if (close < 0) return null

  const end = close + marker.length
  const content = markdown.slice(contentStart, close)
  if (hasParsedEmphasisBoundary(emphasisRanges, markdownOffset + start, markdownOffset + end, tag)) {
    return { text: markdown.slice(start, end), end }
  }

  return { text: `<${tag}>${markdownInlineToHtmlText(content)}</${tag}>`, end }
}

function isAsteriskListMarker(markdown: string, start: number): boolean {
  const lineStart = markdown.lastIndexOf('\n', start - 1) + 1
  const indentation = markdown.slice(lineStart, start)
  if (!/^ {0,3}$/.test(indentation)) return false
  return markdown[start + 1] === ' '
}

/// 识别 `<delimiter>***…***</delimiter>` 的粗斜体（既有加粗又有斜体）。
/// 若不按整体处理，`**** **` 里的 `**` 会先被当作加粗开口，紧邻的 `*`
/// 会被判定为标点，导致前文 `前文***粗斜体***后文` 被错误地改写成
/// `前文<strong>*粗斜体</strong>*后文`，破坏往返一致性。
function readPotentialBoldItalicEmphasis(
  markdown: string,
  start: number,
  markdownOffset: number,
  emphasisRanges: readonly ParsedEmphasisRange[],
): { text: string; end: number } | null {
  if (!markdown.startsWith('***', start) || isEscaped(markdown, start)) return null
  // 4 个及以上星号交给普通加粗/斜体逻辑处理，避免抢占边界（如 `****a****`）。
  if (countDelimiterRun(markdown, start, '*') !== 3) return null

  const contentStart = start + 3
  const close = findClosingBoldItalicMarker(markdown, contentStart)
  if (close < 0) return null

  const end = close + 3
  const content = markdown.slice(contentStart, close)
  if (content.length === 0) return null

  const absoluteStart = markdownOffset + start
  const absoluteEnd = markdownOffset + end
  const outer = emphasisRanges.find(range => range.from === absoluteStart && range.to === absoluteEnd)
  const nestedKind = outer?.kind === 'strong' ? 'em' : 'strong'
  if (outer && emphasisRanges.some(range => range.kind === nestedKind
    && range.from === absoluteStart + 1 && range.to === absoluteEnd - 1)) {
    return { text: markdown.slice(start, end), end }
  }

  return { text: `<strong><em>${markdownInlineToHtmlText(content)}</em></strong>`, end }
}

function hasParsedEmphasisBoundary(
  ranges: readonly ParsedEmphasisRange[],
  from: number,
  to: number,
  kind: 'strong' | 'em',
): boolean {
  return ranges.some(range => range.kind === kind && range.from === from && range.to === to)
}

function findClosingBoldItalicMarker(markdown: string, start: number): number {
  let index = start
  while (index < markdown.length) {
    if (isParagraphBreakAt(markdown, index)) return -1
    const codeSpan = readCodeSpan(markdown, index)
    if (codeSpan) {
      index += codeSpan.length
      continue
    }
    if (markdown.startsWith('***', index) && !isEscaped(markdown, index)) {
      const run = countDelimiterRun(markdown, index, '*')
      if (run === 3) return index
      index += run
      continue
    }
    index += 1
  }
  return -1
}

function countDelimiterRun(markdown: string, start: number, delimiter: string): number {
  let count = 0
  while (markdown[start + count] === delimiter) count += 1
  return count
}

function findClosingEmphasisMarker(markdown: string, start: number, marker: '*' | '**'): number {
  let index = start
  while (index < markdown.length) {
    if (isParagraphBreakAt(markdown, index)) return -1
    const codeSpan = readCodeSpan(markdown, index)
    if (codeSpan) {
      index += codeSpan.length
      continue
    }
    if (markdown.startsWith(marker, index) && !isEscaped(markdown, index)) {
      if (marker === '*' && markdown.startsWith('**', index)) {
        index += 2
        continue
      }
      return index
    }
    index += 1
  }
  return -1
}

function isParagraphBreakAt(markdown: string, index: number): boolean {
  return /^(?:\r?\n)[ \t]*(?:\r?\n)/.test(markdown.slice(index))
}

function previousCodePoint(text: string, index: number): string | null {
  if (index <= 0) return null
  return Array.from(text.slice(0, index)).at(-1) ?? null
}

function isEscaped(text: string, index: number): boolean {
  let slashCount = 0
  for (let cursor = index - 1; cursor >= 0 && text[cursor] === '\\'; cursor -= 1) {
    slashCount += 1
  }
  return slashCount % 2 === 1
}

function markdownInlineToHtmlText(markdown: string): string {
  return markdown
    .replace(/\\([\\`*_[\]{}()#+\-.!<>|])/g, '$1')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
}

export type FindResult = { current: number; total: number }
export type SelectionExport = { text: string; markdown: string; html: string }

/**
 * Extract semantic selection text for formulas, tables, task lists, and
 * footnotes. ProseMirror's textBetween intentionally skips non-leaf nodes,
 * which loses task state, footnote labels, and formula delimiters.
 */
function semanticSelectionText(content: any, from: number, to: number, blockSeparator: string): string {
  let text = ''
  let firstBlock = true
  content.nodesBetween(from, to, (node: any, position: number) => {
    let nodeText = ''
    const nodeName = node.type?.name
    if (node.isText) {
      nodeText = node.text.slice(Math.max(from, position) - position, to - position)
    } else if (nodeName === 'footnoteReference') {
      nodeText = `[${node.attrs?.label ?? ''}]`
    } else if (nodeName === 'mathInline') {
      nodeText = `$${node.textContent || '...'}$`
    } else if (nodeName === 'mathBlock') {
      const latex = String(node.textContent || '').trim() || '...'
      nodeText = `$$\n${latex}\n$$`
    } else if (nodeName === 'table') {
      nodeText = semanticTableText(node)
    } else if (node.isTextblock) {
      // Footnote definitions render their Markdown prefix through a hidden
      // widget; normalize it so plain-text copy remains directly readable.
      const definition = node.textContent.match(/^\u2060\[\^([^\]]+)\]:\s*(.*)$/)
      if (definition) nodeText = `[${definition[1]}]: ${definition[2] ?? ''}`
    } else if (nodeName === 'taskItem') {
      nodeText = `${node.attrs?.checked ? '[x] ' : '[ ] '}${node.textContent}`
    } else if (node.isLeaf) {
      // Keep the existing plain-text behavior for images, diagrams and other
      // leaf nodes: they have no textual fallback in a plain copy.
      nodeText = ''
    }

    if (node.isBlock && (nodeText || node.isTextblock)) {
      if (firstBlock) firstBlock = false
      else text += blockSeparator
    }
    text += nodeText

    // Formula nodes own their text child; do not visit it a second time.
    if (['footnoteReference', 'mathInline', 'mathBlock', 'table', 'taskItem'].includes(nodeName)) return false
    return undefined
  })
  return text
}

function semanticTableText(table: any): string {
  const rows: string[] = []
  table.forEach((row: any) => {
    const cells: string[] = []
    row.forEach((cell: any) => {
      const value = semanticSelectionText(cell.content, 0, cell.content.size, ' ')
        .replace(/\s*\n\s*/gu, ' ')
        .trim()
      cells.push(value)
    })
    rows.push(cells.join('\t'))
  })
  return rows.join('\n')
}
/**
 * 把序列化 HTML 转回 Markdown，全程不实例化第二个编辑器。
 * 路径：generateJSON（与 createEditor 的 parse 相同的 HTML→JSON 通道，
 * 但仅构建 schema，无视图、无全局监听）→ 主编辑器的 markdown 扩展
 * serialize → 字面标记保护（== 高亮）。之前的临时 createEditor 会注册
 * 全局事件监听并在销毁时触发主编辑器选区重算，大选区导出（复制、
 * 恢复快照）时表现为选区高亮白闪与导出卡顿。
 */
function markdownFromSerializedHTML(editor: Editor, html: string): string {
  const json = generateJSON(html, editor.extensionManager.extensions) as JSONContent
  // 主编辑器的 markdown 序列化由扩展管理器提供；直接走同一入口。
  const manager = (editor as unknown as {
    markdown?: { serialize: (doc: JSONContent) => string }
  }).markdown
  if (manager?.serialize) {
    // ==高亮 字面保护：无编辑器实例时等价复刻 serializeWithLiteralMarkers
    // 的核心（占位转义）——只有非 code/atom 节点里的字面 ==（如 C(a)==b）
    // 需要转义；真正的 highlight mark 序列化本就输出 ==…==，不在此列。
    const replacements = new Map<string, string>()
    const prefix = `\u0000markleaf-equals-${crypto.randomUUID()}-`
    const schema = editor.schema
    const protect = (node: JSONContent): JSONContent => {
      if (node.type === 'text' && node.text?.includes('=') && !isCodeText(node, schema)) {
        return { ...node, text: node.text.replace(/={2,}/g, (literal: string) => {
          const placeholder = `${prefix}${replacements.size}\u0000`
          replacements.set(placeholder, literal.replace(/=/g, '\\='))
          return placeholder
        }) }
      }
      return node.content ? { ...node, content: node.content.map(protect) } : node
    }
    const protectedJson = protect(json)
    let markdown = manager.serialize(protectedJson)
    for (const [placeholder, literal] of replacements) markdown = markdown.replaceAll(placeholder, literal)
    return markdown
  }
  // 兜底：管理器不可用时回退纯文本（历史上不会走到）。
  return jsonToPlainText(json)
}

function isCodeText(node: { type?: string; content?: { text?: string }[] }, schema: Editor['schema']): boolean {
  const nodeSpec = schema.nodes[node.type ?? '']?.spec
  return Boolean(nodeSpec?.code || nodeSpec?.atom)
}

function jsonToPlainText(node: { type?: string; text?: string; content?: { type?: string; text?: string; content?: unknown[] }[] }): string {
  if (node.type === 'text') return node.text ?? ''
  return (node.content ?? []).map(child => jsonToPlainText(child as { type?: string; text?: string; content?: { type?: string; text?: string; content?: { type?: string; text?: string; content?: unknown[] }[] }[] })).join(node.type === 'paragraph' || node.type === 'heading' ? '\n\n' : '')
}

export function exportEditorSelection(editor: Editor): SelectionExport {
  // 公式/图表浮层源码框是普通 DOM 文本，没有 ProseMirror 选区：
  // 导出只取用户在源码框里真正选中的片段，且不改变焦点或选区。
  const source = expandedSourceElement(editor)
  if (source) {
    const selection = getCodeSelectionOffsets(source)
    const text = (source.textContent ?? '').slice(selection.from, selection.to)
    return { text, markdown: text, html: '' }
  }
  const selection = editor.state.selection
  if (selection.empty) return { text: '', markdown: '', html: '' }
  if (selection instanceof CellSelection) {
    const cellSlice = selection.content()
    const container = document.createElement('div')
    container.append(DOMSerializer.fromSchema(editor.schema).serializeFragment(cellSlice.content))
    let table = container.querySelector('table')
    if (!table) {
      table = document.createElement('table')
      table.append(...Array.from(container.childNodes))
      container.append(table)
    }
    applyTableLayoutDOM(container, true, isTableLayoutEnabled(editor.view))

    // 用主编辑器的 markdown 管线序列化克隆 JSON，不实例化临时编辑器：
    // 临时 createEditor 会注册全局 selectionchange/mouseup 监听与新的
    // ::highlight 名称，销毁时触发主编辑器选区高亮重算——大段选区导出
    // （复制/恢复快照）时表现为高亮白闪、导出慢甚至 GC 阻塞。
    const temporary = document.createElement('div')
    temporary.append(table.cloneNode(true))
    const markdown = markdownFromSerializedHTML(editor, container.innerHTML)

    const text = Array.from(table.querySelectorAll('tr')).map((row) => (
      Array.from(row.querySelectorAll('th,td'))
        .map((cell) => (cell.textContent ?? '').replace(/\s*\n\s*/gu, ' ').trim())
        .join('\t')
    )).join('\n')

    return { text, markdown, html: container.innerHTML }
  }
  const slice = editor.state.doc.slice(selection.from, selection.to)
  const container = document.createElement('div')
  container.append(DOMSerializer.fromSchema(editor.schema).serializeFragment(slice.content))
  const markdown = markdownFromSerializedHTML(editor, container.innerHTML)
  return {
    text: semanticSelectionText(slice.content, 0, slice.content.size, '\n'),
    markdown,
    html: container.innerHTML,
  }
}

export function findInEditor(
  editor: Editor,
  query: string,
  caseSensitive: boolean,
  wholeWord: boolean,
  backwards = false,
): FindResult {
  const matches = findEditorMatches(editor, query, caseSensitive, wholeWord)
  if (matches.length === 0) {
    setFindHighlights(editor, [], -1)
    return { current: 0, total: 0 }
  }
  const previous = findHighlightKey.getState(editor.state)
  const sameMatches = previous?.matches.length === matches.length
    && previous.matches.every((match, index) => match.from === matches[index]?.from && match.to === matches[index]?.to)
  const previousIndex = sameMatches ? previous?.current ?? -1 : -1
  const current = backwards
    ? (previousIndex <= 0 ? matches.length - 1 : previousIndex - 1)
    : (previousIndex + 1) % matches.length
  setFindHighlights(editor, matches, current)
  scrollCurrentMatchIntoView(editor)
  return { current: current + 1, total: matches.length }
}

export function replaceCurrentInEditor(
  editor: Editor,
  query: string,
  replacement: string,
  caseSensitive: boolean,
  wholeWord: boolean,
): FindResult {
  const matches = findEditorMatches(editor, query, caseSensitive, wholeWord)
  const highlight = findHighlightKey.getState(editor.state)
  const selected = highlight?.current === undefined ? undefined : matches[highlight.current]
  if (selected) editor.view.dispatch(editor.state.tr.insertText(replacement, selected.from, selected.to))
  return findInEditor(editor, query, caseSensitive, wholeWord)
}

export function replaceAllInEditor(
  editor: Editor,
  query: string,
  replacement: string,
  caseSensitive: boolean,
  wholeWord: boolean,
): number {
  const matches = findEditorMatches(editor, query, caseSensitive, wholeWord)
  if (matches.length === 0) return 0
  const transaction = editor.state.tr
  for (const match of [...matches].reverse()) transaction.insertText(replacement, match.from, match.to)
  editor.view.dispatch(transaction)
  setFindHighlights(editor, [], -1)
  return matches.length
}

export function clearFindHighlights(editor: Editor): void {
  setFindHighlights(editor, [], -1)
}

function setFindHighlights(editor: Editor, matches: TextMatch[], current: number): void {
  editor.view.dispatch(editor.state.tr.setMeta(findHighlightKey, { matches, current }).setMeta('skipTrailingNode', true))
}

function scrollCurrentMatchIntoView(editor: Editor): void {
  const current = editor.view.dom.querySelector<HTMLElement>('.markleaf-find-match-current')
  current?.scrollIntoView?.({ block: 'center', behavior: 'smooth' })
}

function findEditorMatches(editor: Editor, query: string, caseSensitive: boolean, wholeWord: boolean) {
  if (!query) return []
  const escaped = query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const expression = new RegExp(
    wholeWord ? `(?<![\\p{L}\\p{N}_])${escaped}(?![\\p{L}\\p{N}_])` : escaped,
    caseSensitive ? 'gu' : 'giu',
  )
  const matches: Array<{ from: number; to: number }> = []
  editor.state.doc.descendants((node, position) => {
    if (!node.isTextblock) return
    // Node.textContent omits inline atoms but positions include their nodeSize.
    // Search contiguous text across marks, keeping each run's real position.
    let text = ''
    let start = position + 1
    const collect = (): void => {
      for (const match of text.matchAll(expression)) {
        matches.push({ from: start + match.index, to: start + match.index + match[0].length })
      }
    }
    node.forEach((child, offset) => {
      if (child.isText) text += child.text ?? ''
      else { collect(); text = ''; start = position + 1 + offset + child.nodeSize }
    })
    collect()
    return false
  })
  return matches
}

export function getEditorCommandState(editor: Editor): EditorCommandState {
  const tableRect = getTableOperationRect(editor)
  let headingLevel: number | null = null
  for (let level = 1; level <= 6; level += 1) {
    if (editor.isActive('heading', { level })) {
      headingLevel = level
      break
    }
  }

  const inTable = editor.isActive('table')
  const currentCell = editor.getAttributes('tableCell')
  const currentHeader = editor.getAttributes('tableHeader')
  const align = (currentCell.align ?? currentHeader.align) as unknown
  const tableAlign = align === 'left' || align === 'center' || align === 'right' ? align : null
  const mathMode = getSelectedMathMode(editor)
  const selectedMath = getSelectedMath(editor)
  const mathNumber = selectedMath && selectedMath.node.type.name === 'mathBlock'
    ? mathNumberFromLatex(selectedMath.node.textContent)
    : null
  const selectedImage = getSelectedImage(editor)
  const currentCodeBlock = getCurrentCodeBlock(editor)
  const frontMatterActive = editor.isActive('frontMatter')
  const frontMatterText = frontMatterActive ? editor.state.selection.$from.parent.textContent : null
  const selectedMermaid = getSelectedMermaid(editor)
  let mermaidCount = 0
  editor.state.doc.descendants((node) => {
    if (node.type.name === 'mermaid' || isMermaidCodeBlock(node)) mermaidCount += 1
  })
  const footnoteDefinition = parseFootnoteDefinitionText(editor.state.selection.$from.parent.textContent)
  const caption = selectedImage
    ? (typeof selectedImage.attrs.caption === 'string' && selectedImage.attrs.caption.length > 0 ? selectedImage.attrs.caption : null)
    : (() => {
        const table = getTableAtSelection(editor)
        return table && typeof table.node.attrs.caption === 'string' && table.node.attrs.caption.length > 0 ? table.node.attrs.caption : null
      })()

  return {
    canUndo: editor.can().undo?.() ?? false,
    canRedo: editor.can().redo?.() ?? false,
    hasSelection: expandedSourceElement(editor) ? exportEditorSelection(editor).text.length > 0 : !editor.state.selection.empty,
    expandedSource: !!expandedSourceElement(editor),
    paragraph: editor.isActive('paragraph'),
    headingLevel,
    bold: editor.isActive('bold'),
    italic: editor.isActive('italic'),
    underline: editor.isActive('underline'),
    strike: editor.isActive('strike'),
    highlight: editor.isActive('highlight'),
    code: editor.isActive('code'),
    link: editor.isActive('link'),
    blockquote: editor.isActive('blockquote'),
    codeBlock: editor.isActive('codeBlock'),
    frontMatter: frontMatterActive,
    codeBlockLanguage: currentCodeBlock?.language ?? null,
    codeBlockText: currentCodeBlock?.node.textContent ?? frontMatterText,
    mermaid: editor.isActive('mermaid'),
    mermaidSelected: selectedMermaid !== null,
    mermaidRendered: selectedMermaid !== null && !!(editor.view.nodeDOM(selectedMermaid.from) as Element | null)?.querySelector('.markleaf-mermaid-view svg'),
    mermaidSource: selectedMermaid?.node.textContent ?? null,
    mermaidCount,
    bulletList: editor.isActive('bulletList'),
    orderedList: editor.isActive('orderedList'),
    taskList: editor.isActive('taskList'),
    inTable,
    canResizeTable: isTableLayoutEnabled(editor.view) && !!selectedTable(editor.state) && isResizableTable(selectedTable(editor.state)!.node),
    tableAlign,
    imageSelected: getSelectedImage(editor) !== null,
    imageSource: typeof getSelectedImage(editor)?.attrs.src === 'string' ? getSelectedImage(editor)!.attrs.src as string : null,
    mathInline: mathMode === 'inline',
    mathBlock: mathMode === 'block',
    mathLatex: selectedMath?.node.textContent ?? null,
    mathNumber,
    caption,
    footnoteDefinitionLabel: footnoteDefinition?.label ?? null,
    canStartFormatPainter: false,
    paragraphOperationAvailable: getParagraphOperationRange(editor) !== null,
    linkHref: getSingleLinkTarget(editor)?.href ?? null,
    footnoteReferenceLabel: getSelectedFootnoteReference(editor)?.label ?? null,
    selectionScope: getSelectionScope(editor),
    canDeleteTableRow: !!tableRect && tableRect.bottom - tableRect.top < tableRect.map.height,
    canDeleteTableColumn: !!tableRect && tableRect.right - tableRect.left < tableRect.map.width,
    alertType: editor.isActive('alert') ? String(editor.getAttributes('alert').type) : null,
    canSetAlert: canSetAlertType(editor),
    formatPainterArmed: false,
  }
}

export function getEditorStatus(editor: Editor): EditorStatus {
  const { doc, selection } = editor.state
  const stats = documentStatistics(doc)
  const cursor = rangeStatistics(doc, 0, selection.from)
  return { ...stats, characterCount: stats.nonWhitespaceCharacterCount,
    selectedCharacterCount: selection.empty ? 0 : rangeStatistics(doc, selection.from, selection.to).characters,
    blockType: getCurrentBlockType(editor), line: cursor.line, column: cursor.column }
}

function parseTableSize(text?: string): { rows: number; cols: number } {
  const parts = text?.split(',') ?? []
  if (parts.length !== 2) return { rows: 3, cols: 3 }
  const rows = Number(parts[0])
  const cols = Number(parts[1])
  if (!Number.isInteger(rows) || !Number.isInteger(cols) || rows < 1 || cols < 1 || rows > 100 || cols > 100) {
    return { rows: 3, cols: 3 }
  }
  return { rows, cols }
}

function getCurrentBlockType(editor: Editor): EditorStatus['blockType'] {
  if (getSelectedImage(editor)) return 'image'
  if (isFootnoteDefinitionBlock(editor.state.selection.$from.parent)) return 'footnoteDefinition'
  if (editor.isActive('table')) return 'table'
  if (editor.isActive('taskList')) return 'taskList'
  if (editor.isActive('bulletList')) return 'bulletList'
  if (editor.isActive('orderedList')) return 'orderedList'
  // Mermaid 图表在协议层仍按代码块上报，避免原生侧出现未知枚举值。
  if (editor.isActive('mermaid')) return 'codeBlock'
  if (editor.isActive('codeBlock')) return 'codeBlock'
  if (editor.isActive('blockquote')) return 'blockquote'
  if (editor.isActive('alert')) return 'alert'
  for (let level = 1; level <= 6; level += 1) {
    if (editor.isActive('heading', { level })) {
      return `heading${level}` as EditorStatus['blockType']
    }
  }
  return 'paragraph'
}

export function sanitizePastedHtml(html: string): string {
  const parsed = new DOMParser().parseFromString(html, 'text/html')
  parsed.querySelectorAll('script, style, iframe, object, embed, svg, math').forEach((node) => node.remove())

  for (const figure of Array.from(parsed.body.querySelectorAll('figure.markleaf-figure'))) {
    const image = figure.querySelector('img')
    if (!image) continue

    const caption = figure.querySelector('figcaption')?.textContent?.trim()
    if (caption && !image.getAttribute('data-markleaf-caption')) {
      image.setAttribute('data-markleaf-caption', caption)
    }
    figure.replaceWith(image)
  }

  for (const image of Array.from(parsed.body.querySelectorAll('img'))) {
    const markdownPath = getMarkLeafImagePath(image)
    if (!markdownPath) {
      image.remove()
      continue
    }

    image.setAttribute('src', markdownPath)
    image.setAttribute('data-markleaf-path', markdownPath)
  }

  for (const element of Array.from(parsed.body.querySelectorAll('*'))) {
    for (const attribute of Array.from(element.attributes)) {
      const name = attribute.name.toLowerCase()
      if (name.startsWith('on') || name === 'style' || name === 'srcdoc') {
        element.removeAttribute(attribute.name)
      }
    }

    for (const attributeName of ['href', 'src']) {
      const value = element.getAttribute(attributeName)
      if (element.tagName.toLowerCase() === 'img' && attributeName === 'src' && getMarkLeafImagePath(element)) {
        continue
      }
      if (value
        && !value.trim().startsWith('#')
        && !isAllowedLink(value)) {
        element.removeAttribute(attributeName)
      }
    }
  }

  return parsed.body.innerHTML
}

export function getEditorCommandPresentation(
  editor: Editor,
  context: EditorActionContext = { readOnly: !editor.isEditable },
  overrides: Partial<EditorCommandState> = {},
) {
  const state = { ...getEditorCommandState(editor), ...overrides }
  return { ...state, actions: resolveEditorActions(state, context), semanticContext: getEditorSemanticContext(state, context.sourceMode) }
}

export function executeEditorCommand(
  editor: Editor,
  command: string,
  text?: string,
  coordinates?: { left: number; top: number },
  applyToCurrentTextBlockWhenEmpty = false,
): boolean {
  if (!isHostCommandAllowed(command, { readOnly: !editor.isEditable, documentType: 'markdown' })) return false
  const expanded = executeExpandedSourceCommand(editor, command, text)
  if (expanded !== undefined) return expanded
  if (['addRowBefore', 'addRowAfter', 'deleteRow', 'addColumnBefore', 'addColumnAfter', 'deleteColumn',
    'alignTableLeft', 'alignTableCenter', 'alignTableRight', 'deleteTable', 'setTableCaption'].includes(command)) {
    const rect = getTableOperationRect(editor)
    if (!rect || !editor.isEditable) return false
    if (command === 'deleteRow' && rect.bottom - rect.top >= rect.map.height) return false
    if (command === 'deleteColumn' && rect.right - rect.left >= rect.map.width) return false
  }
  const chain = editor.chain().focus()
  const commands: Record<string, () => boolean> = {
    undo: () => chain.undo().run(),
    redo: () => chain.redo().run(),
    deleteSelection: () => chain.deleteSelection().run(),
    pasteText: () => typeof text === 'string' && editor.view.pasteText(text),
    pasteHtml: () => typeof text === 'string' && editor.view.pasteHTML(text),
    toggleBold: () => toggleInlineMark(editor, 'bold', applyToCurrentTextBlockWhenEmpty),
    toggleItalic: () => toggleInlineMark(editor, 'italic', applyToCurrentTextBlockWhenEmpty),
    setLink: () => {
      if (!text || !isAllowedLink(text)) {
        return false
      }

      if (editor.state.selection.empty && !getSingleLinkTarget(editor)) {
        return chain.insertContent({
          type: 'text',
          text,
          marks: [{ type: 'link', attrs: { href: text } }],
        }).run()
      }

      return chain.extendMarkRange('link').setLink({ href: text }).run()
    },
    removeLink: () => {
      const target = getSingleLinkTarget(editor)
      if (!target) return false
      const { from, to } = editor.state.selection
      return chain.setTextSelection({ from: target.from, to: target.to }).unsetLink().setTextSelection({ from, to }).run()
    },
    setParagraph: () => chain.setParagraph().run(),
    clearFormat: () => clearParagraphFormat(editor),
    // Android 宿主工具条：拷贝已由宿主经 exportSelection 写入系统剪贴板，这里只删选区
    cut: () => { editor.commands.deleteSelection(); return true },
    insertLineBefore: () => insertLineAroundBlock(editor, 'before'),
    insertLineAfter: () => insertLineAroundBlock(editor, 'after'),
    duplicateParagraph: () => duplicateCurrentParagraph(editor),
    deleteParagraph: () => deleteCurrentParagraph(editor),
    insertMathInline: () => insertMath(editor, 'inline', text),
    insertMathBlock: () => insertMath(editor, 'block', text),
    insertMermaid: () => insertMermaid(editor),
    showFrontMatter: () => showFrontMatter(editor),
    insertAlertNote: () => setAlertType(editor, 'NOTE'),
    insertAlertTip: () => setAlertType(editor, 'TIP'),
    insertAlertImportant: () => setAlertType(editor, 'IMPORTANT'),
    insertAlertWarning: () => setAlertType(editor, 'WARNING'),
    insertAlertCaution: () => setAlertType(editor, 'CAUTION'),
    cancelAlert: () => cancelAlert(editor),
    setCodeHighlightVisible: () => {
      setCodeHighlightVisible(editor, text === '1')
      return true
    },
    setCodeBlockLanguage: () => setCodeBlockLanguage(editor, text),
    setCodeBlockLanguageAt: () => setCodeBlockLanguageAt(editor, text),
    insertCodeBlockWithLanguage: () => insertCodeBlockWithLanguage(editor, text),
    formatCodeBlock: () => {
      const current = getCurrentCodeBlock(editor)
      if (!editor.isEditable || !current || !isFormatterSupportedLanguage(current.language)) return false
      if (!editor.state.selection.empty) {
        void formatSelectedCodeBlock(editor)
      } else {
        void formatCurrentCodeBlock(editor)
      }
      return true
    },
    normalizeInlineCode: () => normalizeCurrentInlineCode(editor),
    editMath: () => expandSelectedMath(editor),
    viewMathSource: () => expandSelectedMath(editor),
    editMermaid: () => expandSelectedMermaid(editor),
    viewMermaidSource: () => expandSelectedMermaid(editor),
    updateMermaid: () => renderSelectedMermaidCodeBlock(editor) || updateMermaid(editor, text),
    rerenderMermaid: () => rerenderSelectedMermaid(editor),
    rerenderAllMermaid: () => {
      if (editor.isEditable) renderAllMermaidCodeBlocks(editor)
      rerenderMermaidElements(editor.view.dom)
      return true
    },
    deleteMermaid: () => deleteMermaid(editor),
    insertFootnote: () => insertFootnote(editor, text),
    resetFootnoteLabel: () => resetFootnoteLabel(editor, text),
    goToFootnoteReference: () => goToFootnoteReference(editor, text),
    goToFootnoteDefinition: () => scrollToFootnoteDefinition(editor, text ?? getSelectedFootnoteReference(editor)?.label ?? ''),
    deleteFootnoteReference: () => {
      const reference = getSelectedFootnoteReference(editor)
      if (!reference) return false
      editor.view.dispatch(editor.state.tr.delete(reference.from, reference.to).scrollIntoView())
      return true
    },
    clearFootnoteReferences: () => clearFootnoteReferences(editor),
    deleteFootnote: () => deleteFootnote(editor),
    updateMath: () => updateMath(editor, text),
    setMathNumber: () => changeMathNumber(editor, text),
    convertMath: () => convertMath(editor),
    deleteMath: () => deleteMath(editor),
    selectAll: () => editor.commands.selectAll(),
    exitCode: () => exitCodeBlock(editor),
    setHeading1: () => chain.setHeading({ level: 1 }).run(),
    setHeading2: () => chain.setHeading({ level: 2 }).run(),
    setHeading3: () => chain.setHeading({ level: 3 }).run(),
    setHeading4: () => chain.setHeading({ level: 4 }).run(),
    setHeading5: () => chain.setHeading({ level: 5 }).run(),
    setHeading6: () => chain.setHeading({ level: 6 }).run(),
    toggleUnderline: () => toggleInlineMark(editor, 'underline', applyToCurrentTextBlockWhenEmpty),
    toggleStrike: () => toggleInlineMark(editor, 'strike', applyToCurrentTextBlockWhenEmpty),
    toggleHighlight: () => toggleInlineMark(editor, 'highlight', applyToCurrentTextBlockWhenEmpty),
    toggleCode: () => typeof text === 'string'
      ? chain.insertContent({ type: 'text', text, marks: [{ type: 'code' }] }).run()
      : chain.toggleCode().run(),
    promoteHeading: () => promoteHeadingLevel(editor),
    demoteHeading: () => demoteHeadingLevel(editor),
    toggleBulletList: () => chain.toggleBulletList().run(),
    toggleOrderedList: () => chain.toggleOrderedList().run(),
    toggleTaskList: () => chain.toggleTaskList().run(),
    indentListItem: () => indentListItem(editor),
    outdentListItem: () => outdentListItem(editor),
    toggleBlockquote: () => chain.toggleBlockquote().run(),
    toggleCodeBlock: () => chain.toggleCodeBlock().run(),
    insertHorizontalRule: () => chain.setHorizontalRule().run(),
    insertTable: () => {
      const size = parseTableSize(text)
      return chain.insertTable({ rows: size.rows, cols: size.cols, withHeaderRow: true }).run()
    },
    fitTableContents: () => tableLayoutCommand(editor, 'fitTableContents'),
    distributeTableColumns: () => tableLayoutCommand(editor, 'distributeTableColumns'),
    resetTableWidths: () => tableLayoutCommand(editor, 'resetTableWidths'),
    addRowBefore: () => chain.addRowBefore().command(({ tr }) => normalizeTableHeader(tr)).run(),
    addRowAfter: () => chain.addRowAfter().command(({ tr }) => normalizeTableHeader(tr)).run(),
    deleteRow: () => chain.deleteRow().command(({ tr }) => normalizeTableHeader(tr)).run(),
    addColumnBefore: () => chain.addColumnBefore().run(),
    addColumnAfter: () => chain.addColumnAfter().run(),
    deleteColumn: () => chain.deleteColumn().run(),
    alignTableLeft: () => alignTableColumn(editor, 'left'),
    alignTableCenter: () => alignTableColumn(editor, 'center'),
    alignTableRight: () => alignTableColumn(editor, 'right'),
    deleteTable: () => chain.deleteTable().run(),
    insertImage: () => {
      if (!text) {
        return false
      }
      const [relativePath = '', alt = '图片'] = text.split('\n', 2)
      if (!relativePath) {
        return false
      }
      const imageChain = editor.chain().focus()
      if (coordinates) {
        const resolved = editor.view.posAtCoords(coordinates)
        if (resolved) {
          imageChain.setTextSelection(resolved.pos)
        }
      }
      return imageChain.setImage({
        src: relativePath,
        alt,
      }).run()
    },
    insertImages: () => {
      const paths: unknown = JSON.parse(text ?? '[]')
      if (!Array.isArray(paths) || !paths.length || !paths.every(path => typeof path === 'string' && path.length > 0)) return false
      return editor.chain().focus().insertContent(paths.map(src => {
        let alt = src.split('/').at(-1) || '图片'
        try { alt = decodeURIComponent(alt) } catch { /* A literal percent is part of the filename. */ }
        return { type: 'image', attrs: { src, alt } }
      })).run()
    },
    rotateImageClockwise: () => rotateSelectedImageClockwise(editor),
    resizeImage: () => resizeImageToPercent(editor, Number(text)),
    changeImage: () => changeImageSource(editor, text),
    setImageCaption: () => changeImageCaption(editor, text),
    setTableCaption: () => changeTableCaption(editor, text),
    appendText: () => {
      if (!text) {
        return false
      }
      editor.commands.setTextSelection(editor.state.doc.content.size)
      return editor.commands.insertContent(text)
    },
    clearBlockHighlight: () => {
      setBlockHighlight(editor, null)
      return true
    },
    setBlockHighlight: () => {
      const position = Number.parseInt(text ?? '', 10)
      if (!Number.isInteger(position) || position < 0 || position > editor.state.doc.content.size) return false
      setBlockHighlight(editor, position)
      return true
    },
    scrollToPosition: () => {
      const commandText = text ?? ''
      const separator = commandText.indexOf('\t')
      const position = Number.parseInt(separator >= 0 ? commandText.slice(0, separator) : commandText, 10)
      if (!Number.isInteger(position) || position < 0) {
        return false
      }

      const headingText = separator >= 0 ? commandText.slice(separator + 1) : undefined
      const heading = resolveOutlineHeading(editor, position, headingText)
      if (!heading) return false
      const success = scrollToOutlineHeading(editor, position, 0, headingText)
      if (success && heading instanceof HTMLElement) highlightOutlineHeading(heading)
      return success
    },
  }

  return commands[command]?.() ?? false
}

export function resetEditorViewport(editor: Editor, editorMount: HTMLElement): void {
  editor.view.dispatch(editor.state.tr.setSelection(Selection.atStart(editor.state.doc)))
  const reset = () => {
    editorMount.scrollTop = 0
    scrollPageTo(0)
  }

  reset()
  window.requestAnimationFrame(() => window.requestAnimationFrame(reset))
}

function scrollPageTo(top: number): void {
  const scrollingElement = document.scrollingElement ?? document.documentElement
  scrollingElement.scrollTop = top
  document.body.scrollTop = top
}

function highlightOutlineHeading(heading: HTMLElement): void {
  const animate = heading.animate?.bind(heading)
  if (animate) {
    for (const animation of heading.getAnimations()) {
      animation.cancel()
    }
    const rootStyle = getComputedStyle(document.documentElement)
    const hlColor = rootStyle.getPropertyValue('--highlight').trim() || '#FFF36D'
    const textColor = rootStyle.getPropertyValue('--text-primary').trim() || 'currentColor'
    animate([
      { backgroundColor: hlColor, boxShadow: `0 0 0 4px ${hlColor}`, color: textColor, offset: 0 },
      { backgroundColor: hlColor, boxShadow: `0 0 0 4px ${hlColor}`, color: textColor, offset: 0.25 },
      { backgroundColor: 'transparent', boxShadow: '0 0 0 4px transparent', color: textColor, offset: 1 },
    ], { duration: 1800, easing: 'ease-out' })
    return
  }

  heading.classList.remove('markleaf-outline-highlight')
  void heading.offsetWidth
  heading.classList.add('markleaf-outline-highlight')
  window.setTimeout(() => heading.classList.remove('markleaf-outline-highlight'), 1800)
}

function toggleInlineMark(
  editor: Editor,
  mark: 'bold' | 'italic' | 'underline' | 'strike' | 'highlight',
  applyToCurrentTextBlockWhenEmpty: boolean,
): boolean {
  const selection = editor.state.selection
  const selectedRange = { from: selection.from, to: selection.to }

  // 数学公式是独立的原子节点，不属于可应用文字格式的范围。
  // 对包含公式的选区执行 toggleBold 时，要避免 Markdown
  // 序列化器把 ** 插入到公式节点边界内部，生成无效的标记嵌套。
  if (mark === 'bold') {
    const from = applyToCurrentTextBlockWhenEmpty && selection.empty && selection.$from.parent.isTextblock
      ? selection.$from.start() : selection.from
    const to = applyToCurrentTextBlockWhenEmpty && selection.empty && selection.$from.parent.isTextblock
      ? selection.$from.end() : selection.to
    const textRanges = getTextRangesExcludingMath(editor, from, to)
    const hasMath = hasMathNodeInRange(editor, from, to)
    if (hasMath) {
      if (textRanges.length === 0) return false
      const bold = editor.schema.marks.bold!
      let allBold = true
      for (const range of textRanges) editor.state.doc.nodesBetween(range.from, range.to, node => {
        if (node.isText && !bold.isInSet(node.marks)) allBold = false
      })
      const transaction = editor.state.tr
      for (const range of textRanges) {
        if (allBold) transaction.removeMark(range.from, range.to, bold)
        else transaction.addMark(range.from, range.to, bold.create())
      }
      editor.view.dispatch(transaction)
      return true
    }
  }

  if (!applyToCurrentTextBlockWhenEmpty || !selection.empty || !selection.$from.parent.isTextblock) {
    const chain = editor.chain().focus()
    if (mark === 'bold') return chain.toggleBold().run()
    if (mark === 'italic') return chain.toggleItalic().run()
    if (mark === 'underline') return chain.toggleUnderline().run()
    if (mark === 'highlight') return chain.toggleMark('highlight').run()
    return chain.toggleStrike().run()
  }

  const cursor = selection.from
  const block = { from: selection.$from.start(), to: selection.$from.end() }
  const chain = editor.chain().focus().setTextSelection(block)
  const result = mark === 'bold'
    ? chain.toggleBold().run()
    : mark === 'italic'
      ? chain.toggleItalic().run()
      : mark === 'underline'
        ? chain.toggleUnderline().run()
        : mark === 'highlight'
          ? chain.toggleMark('highlight').run()
          : chain.toggleStrike().run()
  if (result) editor.commands.setTextSelection(cursor)
  return result
}

function hasMathNodeInRange(editor: Editor, from: number, to: number): boolean {
  let found = false
  editor.state.doc.nodesBetween(from, to, node => {
    if (node.type.name === 'mathInline' || node.type.name === 'mathBlock') {
      found = true
      return false
    }
    return true
  })
  return found
}

function getTextRangesExcludingMath(editor: Editor, from: number, to: number): Array<{ from: number; to: number }> {
  const ranges: Array<{ from: number; to: number }> = []
  const mathStarts = new Set<number>()
  const mathEnds = new Set<number>()

  editor.state.doc.nodesBetween(from, to, (node, position) => {
    if (node.type.name === 'mathInline' || node.type.name === 'mathBlock') {
      mathStarts.add(position)
      mathEnds.add(position + node.nodeSize)
      return false
    }
    return true
  })

  editor.state.doc.nodesBetween(from, to, (node, position) => {
    if (node.type.name === 'mathInline' || node.type.name === 'mathBlock') return false
    if (!node.isText || node.nodeSize <= 0) return true

    let start = Math.max(from, position)
    let end = Math.min(to, position + node.nodeSize)
    const text = node.text ?? ''
    let textStart = start - position
    let textEnd = text.length - (position + node.nodeSize - end)

    // 公式相邻的空格是公式与正文之间的排版分隔符，不属于正文加粗范围。
    if (mathEnds.has(position)) {
      while (textStart < textEnd && /\s/.test(text[textStart] ?? '')) textStart += 1
    }
    if (mathStarts.has(position + node.nodeSize)) {
      while (textEnd > textStart && /\s/.test(text[textEnd - 1] ?? '')) textEnd -= 1
    }
    start = position + textStart
    end = position + textEnd
    if (end > start) {
      const previous = ranges[ranges.length - 1]
      if (previous && previous.to === start) previous.to = end
      else ranges.push({ from: start, to: end })
    }
    return true
  })
  return ranges
}

function promoteHeadingLevel(editor: Editor): boolean {
  const chain = editor.chain().focus()

  // 标题：提升一级（保留行内加粗/斜体等格式）
  const levels = [1, 2, 3, 4, 5, 6] as const
  if (editor.isActive('heading', { level: 1 })) {
    return false
  }
  for (let i = 1; i < levels.length; i++) {
    if (editor.isActive('heading', { level: levels[i] })) {
      return chain.toggleHeading({ level: levels[i - 1]! }).run()
    }
  }

  return false
}

function demoteHeadingLevel(editor: Editor): boolean {
  const chain = editor.chain().focus()

  // 标题：降低一级（保留行内格式）
  const levels = [1, 2, 3, 4, 5, 6] as const
  for (let i = 0; i < levels.length - 1; i++) {
    if (editor.isActive('heading', { level: levels[i] })) {
      return chain.toggleHeading({ level: levels[i + 1]! }).run()
    }
  }
  if (editor.isActive('heading', { level: 6 })) {
    return false
  }
  // 非标题（段落/列表/引用等）：“降低标题级别”不适用，保持原样
  return false
}

function getParagraphOperationRange(editor: Editor): { from: number; to: number; kind: 'paragraph' | 'listItem' } | null {
  const { selection } = editor.state
  if (selection instanceof NodeSelection && selection.node.isTextblock) {
    return { from: selection.from, to: selection.to, kind: 'paragraph' }
  }
  const { $from, $to } = selection
  if (!$from.sameParent($to) || !$from.parent.isTextblock || $from.depth === 0) return null
  for (let depth = $from.depth; depth > 0; depth--) {
    const type = $from.node(depth).type.name
    if (['tableCell', 'tableHeader'].includes(type)) return null
    if (['listItem', 'taskItem'].includes(type)) {
      return { from: $from.before(depth), to: $from.after(depth), kind: 'listItem' }
    }
  }
  return { from: $from.before(), to: $from.after(), kind: 'paragraph' }
}

function insertLineAroundBlock(editor: Editor, position: 'before' | 'after'): boolean {
  const range = getParagraphOperationRange(editor)
  if (!range) return false
  const node = editor.state.doc.nodeAt(range.from)!
  const blank = range.kind === 'listItem'
    ? node.type.createAndFill(node.type.name === 'taskItem' ? { ...node.attrs, checked: false } : node.attrs)
    : editor.state.schema.nodes.paragraph?.createAndFill()
  if (!blank) return false
  const pos = position === 'before' ? range.from : range.to
  const tr = editor.state.tr.insert(pos, blank)
  tr.setSelection(TextSelection.near(tr.doc.resolve(pos + (range.kind === 'listItem' ? 2 : 1))))
  tr.setStoredMarks([])
  editor.view.dispatch(tr.scrollIntoView())
  return true
}

function duplicateCurrentParagraph(editor: Editor): boolean {
  const range = getParagraphOperationRange(editor)
  if (!range) return false
  const blockNode = editor.state.doc.nodeAt(range.from)!
  const transaction = editor.state.tr.insert(range.to, blockNode.copy(blockNode.content))
  editor.view.dispatch(transaction.scrollIntoView())
  return true
}

function deleteCurrentParagraph(editor: Editor): boolean {
  const range = getParagraphOperationRange(editor)
  if (!range) return false
  const transaction = editor.state.tr.delete(range.from, range.to)
  editor.view.dispatch(transaction.scrollIntoView())
  return true
}

function canSetAlertType(editor: Editor): boolean {
  const { selection } = editor.state
  const alertAt = ($pos: typeof selection.$from): number | null => {
    for (let depth = $pos.depth; depth > 0; depth--)
      if ($pos.node(depth).type.name === 'alert') return $pos.before(depth)
    return null
  }
  const from = alertAt(selection.$from), to = alertAt(selection.$to)
  if (from !== to) return false
  if (from !== null || selection.empty) return true
  let crossesAlert = false
  editor.state.doc.nodesBetween(selection.from, selection.to, node => {
    if (node.type.name === 'alert') { crossesAlert = true; return false }
    return true
  })
  return !crossesAlert
}

function setAlertType(editor: Editor, type: AlertType): boolean {
  if (!canSetAlertType(editor)) return false
  const { $from, $to } = editor.state.selection
  for (let depth = $from.depth; depth > 0; depth -= 1) {
    if ($from.node(depth).type.name === 'alert') {
      if ($to.depth < depth || $from.before(depth) !== $to.before(depth)) return false
      return editor.chain().focus().updateAttributes('alert', { type }).run()
    }
  }
  return editor.chain().focus().wrapIn('alert', { type }).run()
}

function cancelAlert(editor: Editor): boolean {
  const { $from, $to } = editor.state.selection
  for (let depth = $from.depth; depth > 0; depth--) {
    const node = $from.node(depth)
    if (node.type.name !== 'alert') continue
    if ($to.depth < depth || $from.before(depth) !== $to.before(depth)) return false
    editor.view.dispatch(editor.state.tr.replaceWith($from.before(depth), $from.after(depth), node.content).scrollIntoView())
    return true
  }
  return false
}

function insertMath(editor: Editor, mode: 'inline' | 'block', text?: string): boolean {
  const nodeType = mode === 'inline' ? 'mathInline' : 'mathBlock'
  const { from, to, empty } = editor.state.selection
  const selectedMath = getSelectedMath(editor)
  const chain = editor.chain().focus()

  // 公式节点已选中时，相同类型的命令打开源码浮窗；另一种公式命令
  // 原地转换节点类型并打开浮窗。
  if (selectedMath) {
    const latex = (text ?? '').trim()
    if (selectedMath.node.type.name === nodeType && latex.length === 0) {
      return expandSourceEditor(editor, selectedMath.from, nodeType)
    }

    const source = latex || selectedMath.node.textContent
    const converted = chain.insertContentAt({ from: selectedMath.from, to: selectedMath.to }, {
      type: nodeType,
      content: source ? [{ type: 'text', text: source }] : undefined,
    }).run()
    if (!converted) return false

    let convertedPosition: number | null = null
    editor.state.doc.descendants((node, position) => {
      if (convertedPosition !== null || node.type.name !== nodeType) return convertedPosition === null
      if (position >= Math.max(0, selectedMath.from - 1)
        && position <= selectedMath.from + 1
        && node.textContent === source) {
        convertedPosition = position
        return false
      }
      return true
    })
    if (convertedPosition === null) return false
    editor.commands.setNodeSelection(convertedPosition)
    return expandSourceEditor(editor, convertedPosition, nodeType)
  }

  // 有选区：直接用选区文本套 $...$ / $$...$$
  if (!empty) {
    const selected = editor.state.doc.textBetween(from, to)
    const inserted = chain.insertContentAt({ from, to }, {
      type: nodeType,
      content: [{ type: 'text', text: selected }],
    }).run()
    if (!inserted || editor.state.doc.nodeAt(from)?.type.name !== nodeType) return false
    editor.commands.setNodeSelection(from)
    return expandSourceEditor(editor, from, nodeType)
  }

  // 无选区：插入传入的 LaTeX 文本
  const latex = (text ?? '').trim()
  const inserted = chain.insertContent({
    type: nodeType,
    content: latex ? [{ type: 'text', text: latex }] : undefined,
  }).run()
  if (!inserted) return false

  let insertedPosition: number | null = null
  editor.state.doc.descendants((node, position) => {
    if (insertedPosition === null && node.type.name === nodeType
      && (latex.length === 0 || node.textContent === latex)
      && position >= Math.max(0, from - 1)) {
      insertedPosition = position
      return false
    }
    return insertedPosition === null
  })
  if (insertedPosition === null) return false
  editor.commands.setNodeSelection(insertedPosition)
  return expandSourceEditor(editor, insertedPosition, nodeType)
}

function insertFootnote(editor: Editor, text?: string): boolean {
  let label = ''
  let note = ''
  try {
    const payload = JSON.parse(text ?? '{}') as { label?: unknown; note?: unknown }
    label = typeof payload.label === 'string' ? payload.label.trim() : ''
    note = typeof payload.note === 'string' ? payload.note.trim() : ''
  } catch {
    return false
  }
  if (!label || !note || /[\[\]\r\n]/.test(label)) return false
  const identity = label.toLowerCase()
  if (footnoteDefinitions(editor).some(definition => definition.label.toLowerCase() === identity)) return false
  let referenceExists = false
  editor.state.doc.descendants(node => {
    if (node.type.name === 'footnoteReference' && String(node.attrs.label).toLowerCase() === identity) referenceExists = true
    return !referenceExists
  })
  if (referenceExists) return false

  return editor.chain().focus().command(({ tr }) => { closeHistory(tr); return true }).insertContent({
    type: 'footnoteReference',
    attrs: { label },
  }).command(({ tr, commands }) => commands.insertContentAt(tr.doc.content.size, [
    {
      type: 'paragraph',
      content: [{ type: 'text', text: `${FOOTNOTE_DEFINITION_SENTINEL}[^${label}]: ${note}` }],
    },
  ])).run()
}

function footnoteDefinitions(editor: Editor): Array<{ pos: number; node: typeof editor.state.doc; label: string }> {
  const definitions: Array<{ pos: number; node: typeof editor.state.doc; label: string }> = []
  editor.state.doc.descendants((node, pos) => {
    if (['codeBlock', 'frontMatter'].includes(node.type.name)) return false
    if (node.type.name !== 'paragraph') return
    const definition = parseFootnoteDefinitionText(node.textContent)
    if (definition) definitions.push({ pos, node, label: definition.label })
  })
  return definitions
}

function getSelectedFootnoteReference(editor: Editor): { label: string; from: number; to: number } | null {
  const selection = editor.state.selection
  if (!(selection instanceof NodeSelection) || selection.node.type.name !== 'footnoteReference') return null
  return { label: String(selection.node.attrs.label), from: selection.from, to: selection.to }
}

function getSingleLinkTarget(editor: Editor): { href: string; from: number; to: number } | null {
  const { selection, schema } = editor.state
  if (!schema.marks.link || selection instanceof NodeSelection || !selection.$from.sameParent(selection.$to)) return null
  const range = getMarkRange(selection.$from, schema.marks.link)
  if (!range || selection.from < range.from || selection.to > range.to) return null
  const mark = editor.state.doc.nodeAt(range.from)?.marks.find(mark => mark.type.name === 'link')
  return mark && typeof mark.attrs.href === 'string' ? { ...range, href: mark.attrs.href } : null
}

function resetFootnoteLabel(editor: Editor, text?: string): boolean {
  let oldLabel = ''
  let newLabel = ''
  try {
    const payload = JSON.parse(text ?? '{}') as { oldLabel?: unknown; newLabel?: unknown }
    oldLabel = typeof payload.oldLabel === 'string' ? payload.oldLabel.trim() : ''
    newLabel = typeof payload.newLabel === 'string' ? payload.newLabel.trim() : ''
  } catch {
    return false
  }
  if (!oldLabel || !newLabel || oldLabel === newLabel || /[\[\]\r\n]/.test(newLabel)) return false
  const definitions = footnoteDefinitions(editor)
  if (!definitions.some(definition => definition.label === oldLabel)
    || definitions.some(definition => definition.label === newLabel)) return false
  const references: number[] = []
  let duplicate = false
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name !== 'footnoteReference') return
    if (node.attrs.label === newLabel) duplicate = true
    if (node.attrs.label === oldLabel) references.push(pos)
  })
  if (duplicate) return false
  const tr = editor.state.tr
  for (const pos of references) {
    const node = tr.doc.nodeAt(pos)!
    tr.setNodeMarkup(pos, undefined, { ...node.attrs, label: newLabel })
  }
  for (const definition of definitions.filter(definition => definition.label === oldLabel).sort((a, b) => b.pos - a.pos)) {
    const match = /\[\^[^\]\n]+\]/.exec(definition.node.textContent)!
    const from = definition.pos + 1 + match.index
    tr.insertText(`[^${newLabel}]`, from, from + match[0].length)
  }
  if (!tr.docChanged) return false
  editor.view.dispatch(tr.scrollIntoView())
  return true
}

function goToFootnoteReference(editor: Editor, labelText?: string): boolean {
  const label = (labelText ?? getCurrentFootnoteDefinition(editor)?.label ?? '').trim()
  if (!label) return false

  const referencePosition = findFirstFootnoteReferencePosition(editor, label)
  if (referencePosition === null) return false

  editor.commands.setTextSelection(referencePosition)
  editor.commands.focus()
  scrollEditorPositionIntoCenter(editor, referencePosition)
  setBlockHighlight(editor, referencePosition)
  return true
}

function clearFootnoteReferences(editor: Editor): boolean {
  const definition = getCurrentFootnoteDefinition(editor)
  if (!definition) return false

  const ranges = collectFootnoteReferenceRanges(editor, definition.label, definition.pos, definition.node.nodeSize)
  if (ranges.length === 0) return false

  let tr = editor.state.tr
  for (const range of ranges.sort((a: { from: number }, b: { from: number }) => b.from - a.from)) {
    tr = tr.delete(range.from, range.to)
  }
  editor.view.dispatch(tr.scrollIntoView())
  return true
}

function deleteFootnote(editor: Editor): boolean {
  const definition = getCurrentFootnoteDefinition(editor)
  if (!definition) return false

  const ranges = collectFootnoteReferenceRanges(editor, definition.label, definition.pos, definition.node.nodeSize)
  ranges.push({ from: definition.pos, to: definition.pos + definition.node.nodeSize })

  let tr = editor.state.tr
  for (const range of ranges.sort((a: { from: number }, b: { from: number }) => b.from - a.from)) {
    tr = tr.delete(range.from, range.to)
  }
  editor.view.dispatch(tr.scrollIntoView())
  return true
}

function getCurrentFootnoteDefinition(editor: Editor): { label: string; node: any; pos: number } | null {
  const { $from } = editor.state.selection
  if ($from.depth <= 0) return null

  const node = $from.parent
  if (node.type.name !== 'paragraph') return null

  const footnote = parseFootnoteDefinitionText(node.textContent)
  if (!footnote) return null

  return {
    label: footnote.label.trim(),
    node,
    pos: $from.before($from.depth),
  }
}

function findFirstFootnoteReferencePosition(editor: Editor, label: string): number | null {
  let firstPosition: number | null = null
  editor.state.doc.descendants((node, position) => {
    if (firstPosition !== null) return false
    if (node.type.name === 'footnoteReference') {
      if (node.attrs.label === label) {
        firstPosition = position
        return false
      }
      return true
    }

    return firstPosition === null
  })
  return firstPosition
}

function collectFootnoteReferenceRanges(
  editor: Editor,
  label: string,
  definitionPos: number,
  definitionSize: number,
): Array<{ from: number; to: number }> {
  const definitionEnd = definitionPos + definitionSize
  const ranges: Array<{ from: number; to: number }> = []

  editor.state.doc.descendants((node, position) => {
    if (position >= definitionPos && position < definitionEnd) return false

    if (node.type.name === 'footnoteReference') {
      if (node.attrs.label === label) {
        ranges.push({ from: position, to: position + node.nodeSize })
      }
      return false
    }

    return true
  })

  return ranges
}

type SelectedMathNode = { type: { name: string }; textContent: string; attrs: Record<string, unknown> }
type SelectedMermaidNode = { type: { name: string }; textContent: string }
type CurrentCodeBlockNode = { node: { type: { name: string }; textContent: string; attrs: Record<string, unknown> }; pos: number; language: string | null }

function getSelectedMath(editor: Editor): { node: SelectedMathNode; from: number; to: number } | null {
  const selection = editor.state.selection
  if (!('node' in selection)) return null
  const node = selection.node as unknown as SelectedMathNode
  if (node.type.name !== 'mathInline' && node.type.name !== 'mathBlock') return null
  return { node, from: selection.from, to: selection.to }
}

function getSelectedMermaid(editor: Editor): { node: SelectedMermaidNode; from: number; to: number } | null {
  const selection = editor.state.selection
  if (!('node' in selection)) return null
  const node = selection.node as unknown as SelectedMermaidNode
  if (node.type.name !== 'mermaid') return null
  return { node, from: selection.from, to: selection.to }
}

function isMermaidCodeBlock(node: { type: { name: string }; attrs?: Record<string, unknown> }): boolean {
  const language = typeof node.attrs?.language === 'string' ? node.attrs.language.toLowerCase() : ''
  return node.type.name === 'codeBlock' && language === MERMAID_CODE_BLOCK_LANGUAGE
}

function getCurrentCodeBlock(editor: Editor): CurrentCodeBlockNode | null {
  if (getSelectionScope(editor) === 'mixed') return null
  const { $from } = editor.state.selection
  for (let depth = $from.depth; depth >= 0; depth -= 1) {
    const node = $from.node(depth)
    if (node.type.name !== 'codeBlock') continue
    const attrs = node.attrs as Record<string, unknown>
    return {
      node: {
        type: node.type,
        textContent: node.textContent,
        attrs,
      },
      pos: depth === 0 ? 0 : $from.before(depth),
      language: typeof attrs.language === 'string' && attrs.language.length > 0 ? attrs.language : null,
    }
  }
  return null
}

function insertMermaid(editor: Editor): boolean {
  const inserted = editor.chain().focus().insertContent({
    type: 'codeBlock',
    attrs: { language: MERMAID_CODE_BLOCK_LANGUAGE },
  }).run()
  if (!inserted) return false

  const selectionPosition = editor.state.selection.from
  let codeBlockPosition: number | null = null
  editor.state.doc.descendants((node, position) => {
    if (position >= selectionPosition) return false
    if (node.type.name === 'codeBlock'
      && node.attrs.language === MERMAID_CODE_BLOCK_LANGUAGE
      && node.textContent.length === 0) {
      codeBlockPosition = position
    }
    return true
  })
  if (codeBlockPosition !== null) {
    editor.commands.setTextSelection(codeBlockPosition + 1)
  }
  return true
}

function showFrontMatter(editor: Editor): boolean {
  if (editor.state.doc.firstChild?.type.name !== 'frontMatter') {
    const frontMatter = editor.state.schema.nodes.frontMatter?.create()
    if (!frontMatter) return false
    editor.view.dispatch(editor.state.tr.insert(0, frontMatter))
  }

  const nodeDom = editor.view.nodeDOM(0)
  const container = nodeDom instanceof HTMLElement
    ? nodeDom.closest<HTMLElement>('.markleaf-front-matter') ?? nodeDom
    : null
  container?.classList.remove('markleaf-front-matter-collapsed')
  return editor.chain().setTextSelection(1).focus().scrollIntoView().run()
}

function setCodeBlockLanguage(editor: Editor, text?: string): boolean {
  const current = getCurrentCodeBlock(editor)
  if (!current) return false
  const language = (text ?? '').trim()
  const scrollingElement = document.scrollingElement
  const scrollTop = scrollingElement?.scrollTop ?? 0
  const scrollLeft = scrollingElement?.scrollLeft ?? 0
  editor.view.dispatch(editor.state.tr.setNodeMarkup(current.pos, undefined, {
    ...current.node.attrs,
    language: language.length > 0 ? language : null,
  }))
  restoreCodeBlockScrollPosition(scrollingElement, scrollTop, scrollLeft)
  return true
}

export async function formatCurrentCodeBlock(editor: Editor): Promise<boolean> {
  const current = getCurrentCodeBlock(editor)
  const language = current?.language
  if (!editor.isEditable || !current || !isFormatterSupportedLanguage(language)) return false

  const result = await formatCode(current.node.textContent, language ?? '')
  const formatted = result.status === 'formatted' ? result.code.replace(/\n$/, '') : null
  if (!formatted || formatted === current.node.textContent) return false

  const { selection } = editor.state
  const contentStart = current.pos + 1
  const contentEnd = contentStart + current.node.textContent.length
  const originalCode = current.node.textContent
  const nextFrom = contentStart + mapOffsetAfterCodeFormatting(
    originalCode,
    formatted,
    selection.from - contentStart,
    selection.empty,
  )
  const nextTo = contentStart + mapOffsetAfterCodeFormatting(
    originalCode,
    formatted,
    selection.to - contentStart,
    selection.empty,
  )
  const transaction = editor.state.tr.replaceWith(
    contentStart,
    contentEnd,
    editor.state.schema.text(formatted),
  ).setMeta('skipTrailingNode', true)
  transaction.setSelection(TextSelection.create(transaction.doc, nextFrom, nextTo))
  const scrollingElement = document.scrollingElement
  const scrollTop = scrollingElement?.scrollTop ?? 0
  const scrollLeft = scrollingElement?.scrollLeft ?? 0
  editor.view.dispatch(transaction.scrollIntoView())
  restoreCodeBlockScrollPosition(scrollingElement, scrollTop, scrollLeft)
  return true
}

function mapOffsetAfterCodeFormatting(
  original: string,
  formatted: string,
  offset: number,
  collapsed: boolean,
): number {
  const clampedOffset = Math.max(0, Math.min(offset, original.length))
  if (formatted === original) return clampedOffset

  let prefixLength = 0
  const maxPrefixLength = Math.min(original.length, formatted.length)
  while (
    prefixLength < maxPrefixLength
    && original[prefixLength] === formatted[prefixLength]
  ) prefixLength += 1

  let suffixLength = 0
  const maxSuffixLength = Math.min(
    original.length - prefixLength,
    formatted.length - prefixLength,
  )
  while (
    suffixLength < maxSuffixLength
    && original[original.length - 1 - suffixLength] === formatted[formatted.length - 1 - suffixLength]
  ) suffixLength += 1

  if (clampedOffset <= prefixLength) return clampedOffset
  const distanceFromEnd = original.length - clampedOffset
  if (distanceFromEnd <= suffixLength) return formatted.length - distanceFromEnd

  const changedOriginalLength = Math.max(0, original.length - prefixLength - suffixLength)
  const changedFormattedLength = Math.max(0, formatted.length - prefixLength - suffixLength)
  const changedOffset = Math.max(0, clampedOffset - prefixLength)
  const mappedChangedOffset = collapsed
    ? Math.round(changedOffset * (changedFormattedLength / Math.max(1, changedOriginalLength)))
    : Math.floor(changedOffset * (changedFormattedLength / Math.max(1, changedOriginalLength)))
  return Math.max(
    prefixLength,
    Math.min(formatted.length - suffixLength, prefixLength + mappedChangedOffset),
  )
}

function commonLeadingWhitespace(source: string): string {
  let prefix: string | null = null
  for (const line of source.split('\n')) {
    if (line.trim().length === 0) continue
    const indent = line.match(/^[ \t]*/)?.[0] ?? ''
    if (prefix === null) {
      prefix = indent
      continue
    }
    let length = 0
    while (length < prefix.length && length < indent.length && prefix[length] === indent[length]) {
      length += 1
    }
    prefix = prefix.slice(0, length)
  }
  return prefix ?? ''
}

export async function formatSelectedCodeBlock(editor: Editor): Promise<boolean> {
  const { selection } = editor.state
  const { $from, $to } = selection
  if (!editor.isEditable || selection.empty || !$from.sameParent($to)) return false

  const parent = $from.parent
  if (parent.type.name !== 'codeBlock') return false
  const attrs = parent.attrs as Record<string, unknown>
  const language = typeof attrs.language === 'string' ? attrs.language : null
  if (!isFormatterSupportedLanguage(language)) return false

  const contentStart = $from.start()
  const contentEnd = contentStart + parent.content.size
  let fromOffset = Math.max(0, selection.from - contentStart)
  let toOffset = Math.min(parent.content.size, selection.to - contentStart)
  if (fromOffset >= toOffset) return false

  // Formatting an arbitrary statement fragment can produce invalid code in its
  // surrounding context, so expand the edit to whole logical lines.
  fromOffset = parent.textContent.lastIndexOf('\n', fromOffset - 1) + 1
  const followingNewline = parent.textContent.indexOf('\n', toOffset)
  toOffset = followingNewline === -1 ? parent.content.size : followingNewline

  const original = parent.textContent.slice(fromOffset, toOffset)

  if (supportsExternalFormatterSelectionLineRanges(language)) {
    const originalLines = parent.textContent.split('\n')
    const startLineIndex = fromOffset === 0 ? 0 : parent.textContent.slice(0, fromOffset).split('\n').length - 1
    const endLineIndex = startLineIndex + original.split('\n').length - 1
    const marked = wrapJavaSelectionWithMarkers(originalLines, startLineIndex, endLineIndex)
    const result = await formatCode(marked.code, language ?? '', {
      startLine: marked.startLine,
      endLine: marked.endLine,
    })
    const formattedFullCode = result.status === 'formatted' ? result.code : null
    if (!formattedFullCode) return false
    const formattedSelection = extractJavaFormattedSelection(formattedFullCode, marked.markerId)
    if (!formattedSelection || formattedSelection.join('\n') === original) return false
    const formatted = formattedSelection.join('\n')

    return replaceSelectedCodeBlockText(
      editor,
      contentStart,
      contentEnd,
      [
        ...originalLines.slice(0, startLineIndex),
        ...formattedSelection,
        ...originalLines.slice(endLineIndex + 1),
      ].join('\n'),
      contentStart + fromOffset,
      contentStart + fromOffset + formatted.length,
    )
  }

  const baseIndent = commonLeadingWhitespace(original)
  const dedented = original.split('\n').map(line => (
    line.startsWith(baseIndent) ? line.slice(baseIndent.length) : line.replace(/^[ \t]+/, '')
  )).join('\n')
  const result = await formatCode(dedented, language ?? '')
  const formattedBody = result.status === 'formatted' ? result.code.replace(/\n$/, '') : null
  if (!formattedBody) return false
  const formatted = formattedBody.split('\n')
    .map(line => (line.trim().length === 0 ? line : baseIndent + line))
    .join('\n')
  if (formatted === original) return false

  const nextCodeText = parent.textContent.slice(0, fromOffset)
    + formatted
    + parent.textContent.slice(toOffset)
  return replaceSelectedCodeBlockText(
    editor,
    contentStart,
    contentEnd,
    nextCodeText,
    contentStart + fromOffset,
    contentStart + fromOffset + formatted.length,
  )
}

function replaceSelectedCodeBlockText(
  editor: Editor,
  contentStart: number,
  contentEnd: number,
  nextCodeText: string,
  selectionStart: number,
  selectionEnd: number,
): boolean {
  const transaction = editor.state.tr.replaceWith(
    contentStart,
    contentEnd,
    editor.state.schema.text(nextCodeText),
  ).setMeta('skipTrailingNode', true)
  transaction.setSelection(TextSelection.create(transaction.doc, selectionStart, selectionEnd))
  const scrollingElement = document.scrollingElement
  const scrollTop = scrollingElement?.scrollTop ?? 0
  const scrollLeft = scrollingElement?.scrollLeft ?? 0
  editor.view.dispatch(transaction.scrollIntoView())
  restoreCodeBlockScrollPosition(scrollingElement, scrollTop, scrollLeft)
  return true
}

function applyLineDiffForRange(
  originalCode: string,
  originalLines: string[],
  formattedLines: string[],
  startLine: number,
  endLine: number,
): { code: string; replacementStart: number; replacementEnd: number } {
  return { code: originalCode, replacementStart: 0, replacementEnd: 0 }
  /*
  const operations = diffFormattedLines(originalLines, formattedLines)
  const operations = diffFormattedLines(originalLines, formattedLines)
  const output: string[] = []
  const operations = diffFormattedLines(originalLines, formattedLines)
  console.log('DEBUG diff', { originalLines, formattedLines, operations, startLine, endLine })
  const output: string[] = []
  let originalIndex = 0
  let formattedIndex = 0
  let replacementStart: number | null = null
  let replacementEnd: number | null = null

  const recordBoundary = (index: number) => {
    if (index === startLine - 1 && replacementStart === null) replacementStart = output.length
    if (index === endLine && replacementEnd === null) replacementEnd = output.length
  }

  let operationIndex = 0
  while (operationIndex < operations.length || originalIndex < originalLines.length) {
    recordBoundary(originalIndex)
    if (operationIndex >= operations.length) {
      output.push(originalLines[originalIndex]!)
      originalIndex += 1
      recordBoundary(originalIndex)
      continue
    }

    if (operations[operationIndex]!.type === 'equal') {
      output.push(originalLines[originalIndex]!)
      formattedIndex += 1
      originalIndex += 1
      recordBoundary(originalIndex)
      operationIndex += 1
      recordBoundary(originalIndex)
      continue
    }

    const deleted: string[] = []
    const inserted: string[] = []
    const hunkOriginalStart = originalIndex
    while (operationIndex < operations.length && operations[operationIndex]!.type !== 'equal') {
      const operation = operations[operationIndex]!
      if (operation.type === 'delete') {
        deleted.push(operation.originalLine!)
        originalIndex += 1
        recordBoundary(originalIndex)
      }
      if (operation.type === 'insert') {
        inserted.push(operation.formattedLine!)
        formattedIndex += 1
      }
      recordBoundary(originalIndex)
      operationIndex += 1
    }

    const intersectsSelection = hunkOriginalStart < endLine && originalIndex > startLine - 1
    if (!intersectsSelection) {
      output.push(...deleted)
    } else {
      const beforeCount = Math.max(0, Math.min(deleted.length, startLine - 1 - hunkOriginalStart))
      const afterCount = Math.max(0, Math.min(deleted.length - beforeCount, originalIndex - endLine))
      const before = deleted.slice(0, beforeCount)
      const after = deleted.slice(deleted.length - afterCount)
      output.push(...before)
      if (replacementStart === null) replacementStart = output.length
      output.push(...inserted)
      if (replacementEnd === null) replacementEnd = output.length
      output.push(...after)
    }
    recordBoundary(originalIndex)
  }

  if (replacementStart === null) replacementStart = output.length
  return {
    code: output.join('\n'),
    replacementStart,
    replacementEnd,
  }
  */
}

export function normalizeCurrentInlineCode(editor: Editor): boolean {
  if (!editor.isEditable || !editor.isActive('code')) return false
  const { from, to } = editor.state.selection
  if (from === to) return false

  const original = editor.state.doc.textBetween(from, to, '\n')
  const normalized = normalizeInlineCodeWhitespace(original)
  if (normalized === original) return false

  const marks = editor.state.doc.resolve(from).marks()
  editor.view.dispatch(editor.state.tr.replaceWith(
    from,
    to,
    editor.state.schema.text(normalized, marks),
  ).scrollIntoView())
  return true
}

type MarkedJavaSelection = {
  code: string
  markerId: string
  startLine: number
  endLine: number
}

function wrapJavaSelectionWithMarkers(
  lines: string[],
  startLineIndex: number,
  endLineIndex: number,
): MarkedJavaSelection {
  const markerId = `markleaf-${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`
  const beginMarker = `// __MARKLEAF_FORMAT_BEGIN_${markerId}__`
  const endMarker = `// __MARKLEAF_FORMAT_END_${markerId}__`
  const markedLines = [...lines]
  markedLines.splice(startLineIndex, 0, beginMarker)
  markedLines.splice(endLineIndex + 2, 0, endMarker)
  return {
    code: markedLines.join('\n'),
    markerId,
    startLine: startLineIndex + 2,
    endLine: endLineIndex + 2,
  }
}

function extractJavaFormattedSelection(formattedCode: string, markerId: string): string[] | null {
  const lines = formattedCode.replace(/\r?\n$/, '').split('\n')
  const beginMarker = `// __MARKLEAF_FORMAT_BEGIN_${markerId}__`
  const endMarker = `// __MARKLEAF_FORMAT_END_${markerId}__`
  const beginIndex = lines.findIndex(line => line.trim() === beginMarker)
  const endIndex = lines.findIndex(line => line.trim() === endMarker)
  if (beginIndex < 0 || endIndex <= beginIndex) return null
  return lines.slice(beginIndex + 1, endIndex)
}

function setCodeBlockLanguageAt(editor: Editor, text?: string): boolean {
  if (!text) return false
  let payload: { position?: unknown; language?: unknown }
  try {
    payload = JSON.parse(text) as { position?: unknown; language?: unknown }
  } catch {
    return false
  }
  if (!Number.isInteger(payload.position) || typeof payload.language !== 'string') return false
  const position = payload.position as number
  const node = editor.state.doc.nodeAt(position)
  if (!node || node.type.name !== 'codeBlock') return false
  const language = payload.language.trim()
  const scrollingElement = document.scrollingElement
  const scrollTop = scrollingElement?.scrollTop ?? 0
  const scrollLeft = scrollingElement?.scrollLeft ?? 0
  editor.view.dispatch(editor.state.tr.setNodeMarkup(position, undefined, {
    ...node.attrs,
    language: language.length > 0 ? language : null,
  }))
  restoreCodeBlockScrollPosition(scrollingElement, scrollTop, scrollLeft)
  return true
}

function restoreCodeBlockScrollPosition(
  scrollingElement: Element | null,
  scrollTop: number,
  scrollLeft: number,
): void {
  if (!(scrollingElement instanceof HTMLElement)) return
  scrollingElement.scrollTop = scrollTop
  scrollingElement.scrollLeft = scrollLeft
  window.requestAnimationFrame(() => {
    scrollingElement.scrollTop = scrollTop
    scrollingElement.scrollLeft = scrollLeft
  })
}

function insertCodeBlockWithLanguage(editor: Editor, text?: string): boolean {
  const language = (text ?? '').trim()
  const success = editor.chain().focus().toggleCodeBlock().run()
  if (!success) return false
  const current = getCurrentCodeBlock(editor)
  if (!current) return false
  editor.view.dispatch(editor.state.tr.setNodeMarkup(current.pos, undefined, {
    ...current.node.attrs,
    language: language.length > 0 ? language : null,
  }))
  return true
}

function updateMermaid(editor: Editor, text?: string): boolean {
  const source = (text ?? '').trim()
  const selected = getSelectedMermaid(editor)
  if (!selected || !source) return false
  return editor.chain().focus().insertContentAt(
    { from: selected.from, to: selected.to },
    { type: 'mermaid', content: [{ type: 'text', text: source }] },
  ).run()
}

export async function exportSelectedMermaidImage(editor: Editor, format: MermaidImageFormat): Promise<MermaidImageExport> {
  const selected = getSelectedMermaid(editor)
  if (!selected) throw new Error('Select one rendered diagram')
  const dom = editor.view.nodeDOM(selected.from)
  if (!(dom instanceof Element)) throw new Error('Diagram is unavailable')
  return exportMermaidImage(dom, format)
}

function rerenderSelectedMermaid(editor: Editor): boolean {
  const selected = getSelectedMermaid(editor)
  if (!selected) return false
  const dom = editor.view.nodeDOM(selected.from)
  return rerenderMermaidElement(dom instanceof Element ? dom : null)
}

function expandSelectedMermaid(editor: Editor): boolean {
  const selected = getSelectedMermaid(editor)
  if (!selected) return false
  return expandSourceEditor(editor, selected.from, 'mermaid')
}

function renderMermaidCodeBlockAt(editor: Editor, position: number): boolean {
  const node = editor.state.doc.nodeAt(position)
  if (!node || !isMermaidCodeBlock(node)) return false
  const mermaidNode = editor.state.schema.nodes.mermaid
  if (!mermaidNode) return false
  const source = node.textContent
  editor.view.dispatch(editor.state.tr.replaceWith(
    position,
    position + node.nodeSize,
    mermaidNode.create(null, source ? editor.state.schema.text(source) : undefined),
  ))
  return true
}

function renderSelectedMermaidCodeBlock(editor: Editor): boolean {
  const { $from } = editor.state.selection
  for (let depth = $from.depth; depth >= 0; depth -= 1) {
    const node = $from.node(depth)
    if (!isMermaidCodeBlock(node)) continue
    return renderMermaidCodeBlockAt(editor, depth === 0 ? 0 : $from.before(depth))
  }
  return false
}

function renderAllMermaidCodeBlocks(editor: Editor): boolean {
  const positions: number[] = []
  editor.state.doc.descendants((node, pos) => {
    if (isMermaidCodeBlock(node)) positions.push(pos)
  })
  for (const position of positions.reverse()) {
    renderMermaidCodeBlockAt(editor, position)
  }
  return positions.length > 0
}

function deleteMermaid(editor: Editor): boolean {
  if (!getSelectedMermaid(editor)) return false
  return editor.chain().focus().deleteSelection().run()
}

function changeMathNumber(editor: Editor, number?: string): boolean {
  const selected = getSelectedMath(editor)
  if (!selected || selected.node.type.name !== 'mathBlock') return false
  const value = (number ?? '').trim()
  if (value && !/^[0-9]+(?:\.[0-9]+)*$/.test(value)) return false
  const source = selected.node.textContent
  const withoutTag = source.replace(/\\tag\{[^{}]*\}\s*$/, '').trimEnd()
  const latex = value ? `${withoutTag} \\tag{${value}}` : withoutTag
  return editor.chain().focus().insertContentAt(
    { from: selected.from, to: selected.to },
    { type: 'mathBlock', content: latex ? [{ type: 'text', text: latex }] : undefined },
  ).run()
}

function updateMath(editor: Editor, text?: string): boolean {
  const latex = (text ?? '').trim()
  const selected = getSelectedMath(editor)
  if (!selected || !latex) return false
  return editor.chain().focus().insertContentAt(
    { from: selected.from, to: selected.to },
    { type: selected.node.type.name, content: [{ type: 'text', text: latex }] },
  ).run()
}

function expandSelectedMath(editor: Editor): boolean {
  const selected = getSelectedMath(editor)
  if (!selected) return false
  const kind = selected.node.type.name === 'mathInline' ? 'mathInline' : 'mathBlock'
  return expandSourceEditor(editor, selected.from, kind)
}

function convertMath(editor: Editor): boolean {
  const selected = getSelectedMath(editor)
  if (!selected) return false
  const targetType = selected.node.type.name === 'mathInline' ? 'mathBlock' : 'mathInline'
  // KaTeX does not support display-only equation tags inside inline math.
  // When converting a block formula to inline, remove a trailing \tag{...}
  // (including surrounding whitespace) while leaving all other source text
  // byte-for-byte untouched.
  const latex = targetType === 'mathInline'
    ? selected.node.textContent.replace(/\s*\\tag\{[^{}]*\}\s*$/u, '')
    : selected.node.textContent
  return editor.chain().focus().command(({ tr }) => { closeHistory(tr); return true }).insertContentAt(
    { from: selected.from, to: selected.to },
    { type: targetType, content: [{ type: 'text', text: latex }] },
  ).run()
}

function deleteMath(editor: Editor): boolean {
  if (!getSelectedMath(editor)) return false
  return editor.chain().focus().deleteSelection().run()
}

function exitCodeBlock(editor: Editor): boolean {
  if (getSelectionScope(editor) === 'mixed') return false
  if (editor.isActive('frontMatter')) {
    const frontMatter = editor.state.doc.firstChild
    if (frontMatter?.type.name !== 'frontMatter') return false
    const target = Math.min(frontMatter.nodeSize + 1, editor.state.doc.content.size)
    return editor.chain().focus().setTextSelection(target).scrollIntoView().run()
  }
  if (!editor.isActive('codeBlock')) return false
  return editor.chain().focus().toggleCodeBlock().run()
}

function clearParagraphFormat(editor: Editor): boolean {
  const { state } = editor
  const names = new Set(['bold', 'italic', 'underline', 'strike', 'highlight', 'code'])
  const tr = state.tr
  if (state.selection.empty) {
    const marks = state.storedMarks ?? state.selection.$from.marks()
    tr.setStoredMarks(marks.filter(mark => !names.has(mark.type.name))).setMeta('addToHistory', false)
  } else {
    for (const name of names) {
      const mark = state.schema.marks[name]
      if (mark) tr.removeMark(state.selection.from, state.selection.to, mark)
    }
  }
  editor.view.dispatch(tr)
  return true
}

function rotateSelectedImageClockwise(editor: Editor): boolean {
  const selection = editor.state.selection
  const selectedImage = getSelectedImage(editor)
  if (!selectedImage) {
    return false
  }

  const rotation = normalizeImageRotation(selectedImage.attrs.rotation)
  const nextRotation = ((rotation + 90) % 360) as ImageMetadata['rotation']

  // 统一为「百分比宽度 + 宽高比」：widthPercent 是设定宽度，旋转不改变它，
  // 仅宽高比取倒数（宽高互换），保证旋转后图片宽度仍为设定宽度。
  let widthPercent = typeof selectedImage.attrs.widthPercent === 'number' ? selectedImage.attrs.widthPercent : null
  let aspectRatio = typeof selectedImage.attrs.aspectRatio === 'number' ? selectedImage.attrs.aspectRatio : null

  if (widthPercent === null || aspectRatio === null) {
    // 像素尺寸（或尚未有尺寸信息）：换算成百分比，统一后续处理。
    const nodeDom = editor.view.nodeDOM(selection.from) as HTMLElement | null
    const frame = nodeDom?.matches('.markleaf-image-frame')
      ? nodeDom
      : nodeDom?.querySelector<HTMLElement>('.markleaf-image-frame')
    const image = frame?.querySelector<HTMLImageElement>('img')
    const currentWidth = typeof selectedImage.attrs.width === 'number'
      ? selectedImage.attrs.width
      : frame?.offsetWidth || image?.naturalWidth || null
    const currentHeight = typeof selectedImage.attrs.height === 'number'
      ? selectedImage.attrs.height
      : frame?.offsetHeight || image?.naturalHeight || null
    if (currentWidth !== null && currentHeight !== null && currentWidth > 0) {
      widthPercent = Math.round(currentWidth / getPageWidth() * 100)
      aspectRatio = currentHeight / currentWidth
    }
  }

  if (widthPercent === null || aspectRatio === null) {
    return false
  }

  editor.view.dispatch(editor.state.tr.setNodeMarkup(selection.from, undefined, {
    ...selectedImage.attrs,
    widthPercent,
    aspectRatio: 1 / aspectRatio,
    width: null,
    height: null,
    rotation: nextRotation,
  }))

  editor.commands.setNodeSelection(selection.from)
  return true
}

function resizeImageToPercent(editor: Editor, percent: number): boolean {
  const selection = editor.state.selection
  const selectedImage = getSelectedImage(editor)
  if (!selectedImage || !Number.isFinite(percent) || percent <= 0) {
    return false
  }

  const nodeDom = editor.view.nodeDOM(selection.from) as HTMLElement | null
  const frame = nodeDom?.matches('.markleaf-image-frame')
    ? nodeDom
    : nodeDom?.querySelector<HTMLElement>('.markleaf-image-frame')
  const image = frame?.querySelector<HTMLImageElement>('img')

  let aspectRatio = typeof selectedImage.attrs.aspectRatio === 'number'
    ? selectedImage.attrs.aspectRatio
    : null
  if (aspectRatio === null) {
    const currentWidth = typeof selectedImage.attrs.width === 'number'
      ? selectedImage.attrs.width
      : image?.naturalWidth ?? null
    const currentHeight = typeof selectedImage.attrs.height === 'number'
      ? selectedImage.attrs.height
      : image?.naturalHeight ?? null
    aspectRatio = currentWidth !== null && currentHeight !== null && currentWidth > 0
      ? currentHeight / currentWidth
      : null
  }
  if (aspectRatio === null) {
    return false
  }

  editor.view.dispatch(editor.state.tr.setNodeMarkup(selection.from, undefined, {
    ...selectedImage.attrs,
    widthPercent: Math.round(percent),
    aspectRatio,
    width: null,
    height: null,
  }))
  editor.commands.setNodeSelection(selection.from)
  return true
}

function changeImageSource(editor: Editor, src?: string): boolean {
  const selection = editor.state.selection
  const selectedImage = getSelectedImage(editor)
  if (!selectedImage || !src) {
    return false
  }
  editor.view.dispatch(editor.state.tr.setNodeMarkup(selection.from, undefined, {
    ...selectedImage.attrs,
    src,
    rotation: 0,
    aspectRatio: null,
    width: null,
    height: null,
  }))
  return true
}

function changeImageCaption(editor: Editor, caption?: string): boolean {
  const selection = editor.state.selection
  const selectedImage = getSelectedImage(editor)
  if (!selectedImage) {
    return false
  }
  const value = (caption ?? '').trim()
  editor.view.dispatch(editor.state.tr.setNodeMarkup(selection.from, undefined, {
    ...selectedImage.attrs,
    caption: value.length > 0 ? value : null,
  }))
  return true
}

type SelectedTableNode = { type: { name: string }; attrs: Record<string, unknown> }

function getTableAtSelection(editor: Editor): { node: SelectedTableNode; pos: number } | null {
  const { $from } = editor.state.selection
  for (let depth = $from.depth; depth >= 1; depth--) {
    if ($from.node(depth).type.name === 'table') {
      return { node: $from.node(depth) as SelectedTableNode, pos: $from.before(depth) }
    }
  }
  return null
}

function changeTableCaption(editor: Editor, caption?: string): boolean {
  const table = getTableAtSelection(editor)
  if (!table) {
    return false
  }
  const value = (caption ?? '').trim()
  editor.view.dispatch(editor.state.tr.setNodeMarkup(table.pos, undefined, {
    ...table.node.attrs,
    caption: value.length > 0 ? value : null,
  }))
  return true
}

export function isAllowedLink(value: string): boolean {
  const trimmed = value.trim()
  if (trimmed.startsWith('#') && trimmed.length > 1) return true
  if (isLocalFileLink(trimmed)) {
    return true
  }

  try {
    const url = new URL(trimmed)
    return url.protocol === 'http:' || url.protocol === 'https:' || url.protocol === 'mailto:'
  } catch {
    return false
  }
}

export function isLocalFileLink(value: string): boolean {
  const trimmed = value.trim()
  if (!trimmed || trimmed.startsWith('#') || /^mailto:/i.test(trimmed)) {
    return false
  }
  if (/^file:/i.test(trimmed)) {
    return true
  }
  if (/^(?:\.\.?[\\/]|[\\/]{1,2}|[a-z]:[\\/])/i.test(trimmed)) {
    return true
  }
  return !/^[a-z][a-z\d+.-]*:/i.test(trimmed)
}
