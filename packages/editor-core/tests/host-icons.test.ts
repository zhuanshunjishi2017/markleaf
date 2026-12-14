import { afterEach, describe, expect, it } from 'vitest'
import { createEditor } from '../src/index'

// Segoe 的图标字体只有 Windows 提供。其余宿主上私有区码位会回退成无关的系统字形，
// 所以这两处图标改为内联 SVG。
const markdown = '---\ntitle: 示例\n---\n\n```js\nconst value = 42\n```\n'
const editors: ReturnType<typeof createEditor>[] = []

afterEach(() => {
  for (const editor of editors.splice(0)) editor.destroy()
  document.body.replaceChildren()
  document.documentElement.classList.remove('markleaf-host-macos', 'markleaf-host-android', 'markleaf-host-linux', 'markleaf-host-vscode')
})

function mountEditor(source: string) {
  const mount = document.createElement('div')
  document.body.append(mount)
  const editor = createEditor(mount, source, false, {})
  editors.push(editor)
  return mount
}

describe('host-dependent icons', () => {
  it.each(['markleaf-host-macos', 'markleaf-host-android', 'markleaf-host-linux', 'markleaf-host-vscode'])(
    'draws the front matter and copy icons inline on %s', (host) => {
      document.documentElement.classList.add(host)
      const mount = mountEditor(markdown)
      const toggleIcon = mount.querySelector('.markleaf-front-matter-toggle-icon')!
      expect(toggleIcon.querySelector('svg')).not.toBeNull()
      expect(toggleIcon.textContent).toBe('')
      expect(mount.querySelector('.markleaf-code-block-copy svg')).not.toBeNull()
    })

  it('keeps the Segoe glyphs where the icon fonts exist', () => {
    const mount = mountEditor(markdown)
    expect(mount.querySelector('.markleaf-front-matter-toggle-icon')?.textContent).toBe('\ue946')
    expect(mount.querySelector('.markleaf-code-block-copy')?.textContent).toBe('\ue8c8')
  })
})
