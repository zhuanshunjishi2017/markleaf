import { expect, it } from 'vitest'
import { createEditor } from '../src/index'
import { generateExportHtml } from '../src/export-html'

const source = 'def solve(n):\n    # 中文注释\n    return "<tag>&" if n < 3 else n'

it.each(['html', 'pdf', 'image'])('preserves syntax and language in %s output', async format => {
  const host = document.createElement('div')
  document.body.append(host)
  const editor = createEditor(host, '```python\n' + source + '\n```', false)
  try {
    const rawBodyHtml = editor.getHTML()
    const html = await generateExportHtml({ rawBodyHtml, format, resolved: { rootClass: '', css: '' }, baseCss: '', editorLoc: {} })
    const parsed = new DOMParser().parseFromString(html, 'text/html')
    const code = parsed.querySelector('pre > code')!
    expect(code.parentElement?.dataset.language).toBe('python')
    expect(code.textContent).toBe(source)
    expect(code.querySelector('.ml-code-keyword')?.textContent).toBe('def')
    expect(code.querySelector('.ml-code-comment')?.textContent).toBe('# 中文注释')
    expect(code.querySelector('.ml-code-number')?.textContent).toBe('3')
    expect(code.querySelector('tag')).toBeNull()
    expect(html).toContain('content: attr(data-language)')
    expect(html).toContain('.ml-code-keyword { color:')
    expect(editor.getHTML()).toBe(rawBodyHtml)
  } finally {
    editor.destroy()
    host.remove()
  }
})

it('keeps aliases, unknown languages and unlabelled code intact', async () => {
  const rawBodyHtml = '<pre><code class="language-py">return 1</code></pre><pre data-language="custom"><code>x &lt; y</code></pre><pre><code>return 1</code></pre>'
  const html = await generateExportHtml({ rawBodyHtml, format: 'html', resolved: { rootClass: '', css: '' }, baseCss: '', editorLoc: {} })
  const parsed = new DOMParser().parseFromString(html, 'text/html')
  const blocks = parsed.querySelectorAll('pre')
  expect(blocks[0]?.dataset.language).toBe('py')
  expect(blocks[0]?.querySelector('.ml-code-keyword')?.textContent).toBe('return')
  expect(blocks[1]?.dataset.language).toBe('custom')
  expect(blocks[1]?.textContent).toBe('x < y')
  expect(blocks[2]?.outerHTML).toBe('<pre><code>return 1</code></pre>')
})
