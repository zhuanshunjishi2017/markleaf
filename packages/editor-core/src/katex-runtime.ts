import { sharedEditorStrings } from './shared-editor-strings'
type KatexLazyModule = typeof import('./katex-lazy')

type PendingMathRender = {
  latex: string
  displayMode: boolean
  complete?: () => void
}

const pendingRenders = new Map<HTMLElement, PendingMathRender>()
let katexLoader: Promise<KatexLazyModule> | null = null
const visible = new Set<HTMLElement>()
let observer: IntersectionObserver | undefined
let frame = 0
let loading = false
let loadedKatex: KatexLazyModule | null = null

function loadKatex(): Promise<KatexLazyModule> {
  if (!katexLoader) {
    katexLoader = import('./katex-lazy').catch(error => {
      katexLoader = null
      throw error
    })
  }
  return katexLoader
}

export function renderMathToString(latex: string, displayMode = false): string | null {
  if (!loadedKatex) return null
  try {
    return loadedKatex.default.renderToString(latex, {
      displayMode,
      throwOnError: true,
      strict: false,
      trust: false,
    })
  } catch {
    return null
  }
}

export function cancelMathRender(element: HTMLElement): void {
  pendingRenders.delete(element)
  visible.delete(element)
  observer?.unobserve(element)
  element.onclick = null
}

function failed(element: HTMLElement, request: PendingMathRender, unavailable: boolean): void {
  element.textContent = request.latex
  element.dataset.renderState = 'error'
  const labels = sharedEditorStrings(document.documentElement.lang, 'ctrl')
  element.title = unavailable ? labels.mathRetry : labels.mathInvalid
  if (unavailable) element.onclick = () => renderMathElement(element, request.latex, request.displayMode, request.complete)
  request.complete?.()
  element.dispatchEvent(new Event('markleaf-resource', { bubbles: true }))
}

function renderNext(module: KatexLazyModule, element: HTMLElement, templates?: Map<string, ChildNode>): void {
  const request = pendingRenders.get(element)
  pendingRenders.delete(element)
  visible.delete(element)
  observer?.unobserve(element)
  if (!request || !element.isConnected) return
  try {
    const key = (request.displayMode ? 'block:' : 'inline:') + request.latex
    const template = templates?.get(key)
    if (template) {
      element.replaceChildren(template.cloneNode(true))
    } else {
      module.default.render(request.latex, element, {
        displayMode: request.displayMode, throwOnError: true, strict: false, trust: false,
      })
      if (templates && templates.size < 32 && element.firstChild && !element.firstChild.nextSibling) {
        templates.set(key, element.firstChild)
      }
    }
    element.dataset.renderState = 'done'
    request.complete?.()
    element.dispatchEvent(new Event('markleaf-resource', { bubbles: true }))
  } catch {
    failed(element, request, false)
  }
}

function renderSlice(module: KatexLazyModule): void {
  // Reuse identical formula output within this synchronous slice only. Never
  // share mounted nodes, callbacks or cached DOM across frames or documents.
  const templates = pendingRenders.size > 1 ? new Map<string, ChildNode>() : undefined
  const deadline = performance.now() + 7
  do {
    const element = visible.values().next().value ?? pendingRenders.keys().next().value
    if (!element) return
    renderNext(module, element, templates)
  } while (performance.now() < deadline)
}

function schedule(): void {
  if (frame || !loadedKatex || !pendingRenders.size) return
  frame = requestAnimationFrame(() => {
    frame = 0
    renderSlice(loadedKatex!)
    schedule()
  })
}

/// Keep the source readable while the lazy renderer prepares visible formulas first.
export function renderMathElement(element: HTMLElement, latex: string, displayMode: boolean, complete?: () => void): void {
  element.textContent = latex
  element.onclick = null
  element.removeAttribute('title')
  element.dataset.renderState = 'pending'
  pendingRenders.set(element, { latex, displayMode, complete })
  if (typeof IntersectionObserver !== 'undefined') {
    observer ??= new IntersectionObserver(entries => {
      for (const entry of entries) {
        const target = entry.target as HTMLElement
        if (entry.isIntersecting && pendingRenders.has(target)) visible.add(target)
        else visible.delete(target)
      }
    })
    observer.observe(element)
  }
  if (loadedKatex) { schedule(); return }
  if (loading) return
  loading = true
  void loadKatex().then(module => {
    loadedKatex = module
    schedule()
  }, () => {
    for (const [element, request] of pendingRenders) {
      if (element.isConnected) failed(element, request, true)
    }
    observer?.disconnect()
    visible.clear()
    pendingRenders.clear()
  }).finally(() => { loading = false })
}

export async function preloadMathRenderer(): Promise<void> {
  loadedKatex = await loadKatex()
  while (pendingRenders.size) {
    renderSlice(loadedKatex)
    if (pendingRenders.size) await new Promise(resolve => setTimeout(resolve, 0))
  }
}
