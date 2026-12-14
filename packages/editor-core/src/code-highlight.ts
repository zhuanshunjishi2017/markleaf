export type CodeHighlightToken = { from: number; to: number; className: string }

export function normalizeCodeLanguage(value: unknown): string {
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

export function highlightCode(text: string, language: string): CodeHighlightToken[] {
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
  let tokenIndex = 0
  const isIgnored = (position: number) => {
    while (tokenIndex < ignored.length && ignored[tokenIndex]!.to <= position) tokenIndex++
    const token = ignored[tokenIndex]
    return token && token.from <= position && (token.className === 'ml-code-string' || token.className === 'ml-code-comment')
  }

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

function removeOverlappingHighlightTokens(tokens: CodeHighlightToken[]): CodeHighlightToken[] {
  const result: CodeHighlightToken[] = []
  for (const token of tokens.sort((a, b) => a.from - b.from || b.to - a.to)) {
    if (result.length && token.from < result[result.length - 1]!.to) continue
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

// Build text nodes in the target document so code is never interpreted as HTML.
export function renderHighlightedCode(element: HTMLElement, source: string, language: string): void {
  const fragment = element.ownerDocument.createDocumentFragment()
  let position = 0
  for (const token of highlightCode(source, language)) {
    if (token.from < position) continue
    if (token.from > position) fragment.append(element.ownerDocument.createTextNode(source.slice(position, token.from)))
    const span = element.ownerDocument.createElement('span')
    span.className = token.className
    span.textContent = source.slice(token.from, token.to)
    fragment.append(span)
    position = token.to
  }
  if (position < source.length) fragment.append(element.ownerDocument.createTextNode(source.slice(position)))
  element.replaceChildren(fragment)
}
