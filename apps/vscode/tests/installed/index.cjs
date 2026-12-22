const assert = require('node:assert/strict')
const fs = require('node:fs/promises')
const path = require('node:path')
const { setTimeout: sleep } = require('node:timers/promises')
const puppeteer = require('puppeteer-core')
const vscode = require('vscode')

async function until(description, predicate) {
  const end = Date.now() + 45_000
  do {
    const result = await predicate()
    if (result) return result
    await sleep(40)
  } while (Date.now() < end)
  throw new Error('Timed out waiting for ' + description)
}

exports.run = async () => {
  const profile = process.env.MARKLEAF_TEST_PROFILE
  const root = vscode.workspace.workspaceFolders[0].uri.fsPath
  const manifest = require('../../package.json')
  const extension = vscode.extensions.getExtension(manifest.publisher + '.' + manifest.name)
  assert.equal(extension.packageJSON.version, manifest.version)
  const extensions = await fs.realpath(path.resolve(profile, '../extensions'))
  assert.equal(await fs.realpath(path.dirname(extension.extensionPath)), extensions)
  await extension.activate()
  const port = Number((await fs.readFile(path.join(profile, 'DevToolsActivePort'), 'utf8')).split('\n')[0])
  const browser = await puppeteer.connect({ browserURL: 'http://127.0.0.1:' + port, defaultViewport: null })
  try {
    const page = await until('workbench', async () => (await browser.pages()).find(p => p.url().includes('workbench')))
    async function open(name, source) {
      const file = vscode.Uri.file(path.join(root, name + '.md'))
      await fs.writeFile(file.fsPath, source)
      await vscode.commands.executeCommand('vscode.open', file)
      const frame = await until(name, async () => {
        for (const candidate of page.frames()) {
          if (await candidate.evaluate(() => !!document.querySelector('#editor[aria-busy=false] .tiptap')?.editor).catch(() => false)) return candidate
        }
      })
      return { frame, doc: await vscode.workspace.openTextDocument(file) }
    }
    // Exercise the real custom editor and native text editor, including a
    // return to an already-created webview with a different source heading.
    {
      const text = '# Root\n\n' + 'Start\n\n'.repeat(100) + '## First\n\n'
        + 'Middle\n\n'.repeat(100) + '## Second\n\n' + 'End\n\n'.repeat(100)
      const { frame, doc } = await open('outline-navigation', text)
      if (await frame.evaluate(() => !document.querySelector('#outline')?.offsetWidth)) {
        await vscode.commands.executeCommand('markleaf.toggleOutline')
      }
      await frame.waitForSelector('.outline-label', { visible: true })
      await frame.evaluate(() => [...document.querySelectorAll('.outline-label')].find(el => el.textContent === 'First').click())
      await frame.waitForFunction(() => document.querySelector('.tiptap h2').getBoundingClientRect().top < innerHeight)
      await vscode.commands.executeCommand('markleaf.toggleEditor')
      const source = await until('source heading', () => {
        const editor = vscode.window.activeTextEditor
        return editor?.document === doc && editor.selection.active.line === 202 && editor
      })
      source.selection = new vscode.Selection(404, 0, 404, 0)
      source.revealRange(source.selection)
      await vscode.commands.executeCommand('markleaf.toggleEditor')
      await until('second heading in visual viewport', async () => {
        for (const candidate of page.frames()) {
          if (await candidate.evaluate(() => {
            const top = document.querySelectorAll('.tiptap h2')[1]?.getBoundingClientRect().top
            return top >= 0 && top < innerHeight
          }).catch(() => false)) return true
        }
      })
      assert.equal(doc.isDirty, false)
      assert.equal(doc.getText(), text)
      await vscode.commands.executeCommand('workbench.action.closeAllEditors')
    }
    const mixed = 'Hello\n\n~~~js\na\\_b\n~~~\n\n$a+b$\n\n~~~mermaid\ngraph LR\nA --> B\n~~~\n\nA <!-- retain --> note\n\nAfter code\n\n[r]: https://example.org\n'
    const { frame, doc } = await open('mixed', mixed)
    await frame.waitForSelector('.katex')
    await frame.waitForSelector('.markleaf-mermaid-view > svg')
    assert.equal(doc.isDirty, false)
    await frame.evaluate(() => document.querySelector('.tiptap').editor.commands.insertContentAt(2, 'X'))
    await until('synchronized edit', () => doc.isDirty)
    assert.equal(doc.getText(), mixed.replace('Hello', 'HXello'))
    await frame.evaluate(() => {
      const editor = document.querySelector('.tiptap').editor
      editor.state.doc.forEach((node, start) => {
        if (node.textContent === 'After code') editor.view.dispatch(editor.state.tr.insertText('Z', start + node.nodeSize - 1))
      })
    })
    await until('edit after mixed blocks', () => doc.getText().includes('After codeZ'))
    assert.equal(doc.getText(), mixed.replace('Hello', 'HXello').replace('After code', 'After codeZ'))
    assert.ok(await doc.save())
    assert.equal(await fs.readFile(doc.uri.fsPath, 'utf8'), doc.getText())
    await vscode.commands.executeCommand('workbench.action.closeAllEditors')

    const bold = await open('boundary', '**one** two three')
    const change = new vscode.WorkspaceEdit()
    change.replace(bold.doc.uri, bold.doc.lineAt(0).range, '**one two** three')
    assert.ok(await vscode.workspace.applyEdit(change))
    await until('updated emphasis', () => bold.frame.evaluate(() =>
      document.querySelector('.tiptap strong')?.textContent === 'one two'))
    await bold.frame.evaluate(() => {
      const editor = document.querySelector('.tiptap').editor
      editor.view.dispatch(editor.state.tr.insertText('Z', editor.state.doc.content.size - 1))
    })
    await until('edit after emphasis change', () => bold.doc.getText() === '**one two** threeZ')
    assert.ok(await bold.doc.save())
    assert.equal(await fs.readFile(bold.doc.uri.fsPath, 'utf8'), '**one two** threeZ')
    const files = vscode.workspace.getConfiguration('files', bold.doc.uri)
    const editable = () => bold.frame.evaluate(() => document.querySelector('.tiptap').editor.isEditable)
    await files.update('readonlyInclude', { '**/boundary.md': true }, vscode.ConfigurationTarget.Workspace)
    await until('read-only configuration', async () => !await editable())
    await files.update('readonlyInclude', undefined, vscode.ConfigurationTarget.Workspace)
    await until('editable configuration', editable)
    await vscode.commands.executeCommand('workbench.action.closeAllEditors')

    const text = '这是边界测试 a paragraph includes Latin and numbers 12345, 句号。'.repeat(50_000) + 'ENDFINAL'
    const large = await open('long', text)
    const sizes = await large.frame.evaluate(async () => {
      const root = document.querySelector('.tiptap')
      const last = root.lastElementChild.lastChild
      const range = document.createRange()
      range.setStart(last, last.length - 1)
      range.setEnd(last, last.length)
      const viewport = document.documentElement
      scrollTo(0, viewport.scrollHeight)
      await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))
      const rect = range.getBoundingClientRect()
      // The root's client dimensions exclude space reserved for scrollbars.
      return {
        length: root.textContent.length,
        visible: rect.width > 0 && rect.left >= 0 && rect.right <= viewport.clientWidth &&
          rect.top >= 0 && rect.bottom <= viewport.clientHeight,
        overflow: viewport.scrollWidth - viewport.clientWidth,
      }
    })
    assert.deepEqual(sizes, { length: text.length, visible: true, overflow: 0 })
    assert.equal(large.doc.getText(), text)
    assert.equal(large.doc.isDirty, false)
    await large.frame.evaluate(() => {
      const editor = document.querySelector('.tiptap').editor
      editor.view.dispatch(editor.state.tr.insertText('尾', editor.state.doc.content.size - 1))
    })
    await until('long paragraph edit', () => large.doc.isDirty)
    assert.ok(await large.doc.save())
    assert.equal(await fs.readFile(large.doc.uri.fsPath, 'utf8'), text + '尾')
    await fs.writeFile(path.join(profile, 'passed'), vscode.version)
    console.log('VSIX passed on VS Code ' + vscode.version)
  } finally { browser.disconnect() }
}
