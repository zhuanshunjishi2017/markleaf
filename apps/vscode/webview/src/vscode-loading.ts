import { chromeLabel, type ChromeLabel } from './vscode-chrome-strings'

/** Count only structural markers, without materialising every match or line. */
export function largeDocument(source: string): boolean {
  if (source.length >= 256 * 1024) return true
  if (source.length < 1024) return false
  let lines = 0, resources = 0, start = 0
  for (let i = 0; i < source.length; i++) {
    if (source[i] === '\n') {
      if (++lines > 2500 || i - start > 65536) return true
      start = i + 1
    }
    if (source[i] === '$' || source[i] === '|' || source.startsWith('![', i) || source.startsWith('```', i)) {
      if (++resources > 150) return true
    }
  }
  return source.length - start > 65536
}

export function monitorRendering(mount: HTMLElement) {
  const label = (key: ChromeLabel) => chromeLabel(key, document.documentElement.lang || 'en')
  const banner = document.getElementById('startup')
  const retry = document.querySelector<HTMLButtonElement>('#retry-load')
  const status = document.getElementById('resource-status')
  const message = (text: string, enableRetry: boolean) => {
    if (!banner) return
    banner.querySelector('span')!.textContent = text
    banner.hidden = false
    if (retry) retry.disabled = !enableRetry
  }
  let timer: ReturnType<typeof setTimeout> | undefined
  function refresh() {
    if (!status || timer !== undefined) return
    timer = setTimeout(() => {
      timer = undefined
      const failed = mount.querySelector('[data-render-state="error"]')
      status.textContent = failed ? label('resourceError') : ''
      const root = mount.querySelector<HTMLElement>('.tiptap')
      if (root && root.scrollWidth > root.clientWidth + 2) message(label('overflow'), false)
      else if (root && banner && retry?.disabled) banner.hidden = true
    }, 180)
  }
  function resource(event: Event) {
    // Successful formula batches need no per-batch document scan.
    if (status?.textContent || (event.target instanceof HTMLElement && event.target.dataset.renderState === 'error')) refresh()
  }
  function image(event: Event) {
    const el = event.target
    if (!(el instanceof HTMLImageElement) || !el.dataset.markleafPath) return
    if (event.type === 'error') {
      el.dataset.renderState = 'error'
      el.title = label('imageRetry')
    } else if (event.type === 'dblclick' && el.dataset.renderState === 'error') {
      event.stopPropagation()
      el.dataset.renderState = 'pending'
      el.src = el.src
    } else if (event.type === 'load' && el.dataset.renderState) {
      delete el.dataset.renderState
      el.removeAttribute('title')
    }
    refresh()
  }
  const events = ['load', 'error', 'dblclick']
  for (const name of events) mount.addEventListener(name, image, true)
  mount.addEventListener('markleaf-resource', resource)
  window.addEventListener('resize', refresh)
  return {
    loading(source: string) {
      const syncStatus = document.getElementById('sync-status')
      if (syncStatus) syncStatus.textContent = label('loading')
      // Paint the first screen of plain prose immediately. Never attach a
      // partial document to the editor, history, exports or save pipeline.
      const first = source.slice(0, 4096)
      if (/^[\p{L}\p{N} .,!?，。！？、；：\r\n]+$/u.test(first) && !/(?:^|\n)(?: |\d{1,9}\. )|www\./i.test(first)) {
        const preview = document.createElement('div')
        preview.className = 'prose-preview'
        preview.textContent = first
        mount.append(preview)
      }
    },
    parsing() {
      window.dispatchEvent(new Event('markleaf-parsing'))
      mount.querySelector('.prose-preview')?.remove()
    },
    failed: (canRetry: boolean) => message(label('failed'), canRetry),
    refresh,
    dispose() {
      clearTimeout(timer)
      for (const name of events) mount.removeEventListener(name, image, true)
      mount.removeEventListener('markleaf-resource', resource)
      window.removeEventListener('resize', refresh)
    },
  }
}
