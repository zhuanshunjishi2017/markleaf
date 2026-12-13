import { describe, expect, it, vi } from 'vitest'
import { preloadMathRenderer, renderMathElement, renderMathToString } from '../src/katex-runtime'

describe('lazy KaTeX runtime', () => {
  it('does not load KaTeX styles while importing the editor runtime', async () => {
    await import('../src/math')

    expect(document.querySelector('link[href*="katex"]')).toBeNull()
    expect(renderMathToString('x^2')).toBeNull()
  })

  it('renders source immediately and replaces it after the renderer loads', async () => {
    const element = document.createElement('span')
    document.body.append(element)

    renderMathElement(element, 'x^2', false)
    expect(element.textContent).toBe('x^2')
    expect(element.querySelector('.katex')).toBeNull()

    await preloadMathRenderer()
    expect(renderMathToString('x^2')).toContain('katex')
    expect(element.textContent).not.toBe('x^2')
    expect(element.querySelector('.katex')).not.toBeNull()
    element.remove()
  })
  it('reuses formulas within a batch but keeps independent nodes, modes and callbacks', async () => {
    await preloadMathRenderer()
    const katex = (await import('../src/katex-lazy')).default
    const draw = vi.spyOn(katex, 'render')
    const clock = vi.spyOn(performance, 'now').mockReturnValue(1)
    const complete = vi.fn()
    const nodes = Array.from({ length: 4 }, () => document.createElement('span'))
    document.body.append(...nodes)
    try {
      nodes.forEach((node, i) => renderMathElement(node, 'x^2', i >= 2, complete))
      await preloadMathRenderer()
      expect(draw).toHaveBeenCalledTimes(2)
      expect(complete).toHaveBeenCalledTimes(4)
      expect(nodes.map(node => !!node.querySelector('.katex-display'))).toEqual([false, false, true, true])
      expect(new Set(nodes.map(node => node.querySelector('.katex'))).size).toBe(4)
      nodes[0]!.replaceChildren()
      expect(nodes[1]!.querySelector('.katex')).not.toBeNull()
    } finally {
      clock.mockRestore()
      draw.mockRestore()
      nodes.forEach(node => node.remove())
    }
  })
})
