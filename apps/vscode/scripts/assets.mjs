import { createHash } from 'node:crypto'
import { readdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { build } from 'esbuild'

const inventory = 'asset-hashes.json'
async function hashes(dir) {
  const files = {}
  for (const entry of (await readdir(dir, { recursive: true, withFileTypes: true }))) {
    if (!entry.isFile()) continue
    const path = join(entry.parentPath, entry.name)
    const name = path.slice(dir.length + 1).replaceAll('\\', '/')
    if (name === inventory) continue
    const data = await readFile(path)
    if (!data.length) throw new Error('Empty asset ' + name)
    files[name] = createHash('sha256').update(data).digest('hex')
  }
  return files
}

export async function recordAssets(root) {
  const dist = join(root, 'dist')
  const web = join(dist, 'webview')
  const manifest = JSON.parse(await readFile(join(web, '.vite/manifest.json'), 'utf8'))
  const entry = manifest['src/vscode.ts']
  if (!entry?.isEntry || !entry.css?.length || !manifest['src/vscode-export.ts']?.isDynamicEntry)
    throw new Error('Webview entry, CSS or lazy export module missing')
  const files = await hashes(dist)
  function requireAsset(name) {
    if (!Object.hasOwn(files, name)) throw new Error('Missing build asset ' + name)
  }
  for (const name of ['extension.js', 'LICENSE', 'THIRD-PARTY-NOTICES.md', 'export-licenses/INDEX.txt',
    'webview/kernel/editor-core.css', 'webview/kernel/editor-core.js', 'webview/kernel/export-html.js']) requireAsset(name)
  for (const item of Object.values(manifest)) {
    for (const name of [item.file, ...item.css ?? [], ...item.assets ?? []]) requireAsset('webview/' + name)
    for (const key of [...item.imports ?? [], ...item.dynamicImports ?? []]) {
      if (!Object.hasOwn(manifest, key)) throw new Error('Missing manifest import ' + key)
    }
  }
  // Follow static imports and dynamic chunks in the generated JS, including
  // the shared kernel which lives outside Vite's application manifest.
  await build({ absWorkingDir: web, entryPoints: [entry.file], bundle: true, write: false, format: 'esm', platform: 'browser' })
  const kernel = await hashes(join(root, '../../packages/editor-core/dist/renderer'))
  for (const [name, hash] of Object.entries(kernel)) {
    if (files['webview/kernel/' + name] !== hash) throw new Error('Missing or stale kernel asset ' + name)
  }
  await writeFile(join(dist, inventory), JSON.stringify(files, Object.keys(files).sort(), 2) + '\n')
}

export async function verifyAssets(root) {
  const dir = join(root, 'dist')
  const expected = JSON.parse(await readFile(join(dir, inventory), 'utf8'))
  const files = await hashes(dir)
  for (const name of new Set([...Object.keys(expected), ...Object.keys(files)])) {
    if (expected[name] !== files[name]) throw new Error('Missing, modified or unexpected VSIX asset ' + name)
  }
}
