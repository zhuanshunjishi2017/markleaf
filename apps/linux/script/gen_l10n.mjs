#!/usr/bin/env node
// 从 macOS 宿主的 L10n.swift 提取三张翻译表，生成 Linux 宿主的桌面字符串表。
//
//   node apps/linux/script/gen_l10n.mjs           写入 apps/linux/markleaf/l10n/desktop-strings.json
//   node apps/linux/script/gen_l10n.mjs --check   只比对：有不一致时以非零退出
//
// 两端用同一种键模型（简体中文原文为键），所以 macOS 已经翻好的桌面文案 Linux 可以直接
// 复用；Linux 专有的词条不在这里，写在 l10n/supplement.rs。
// 生成文件入库，构建不依赖这个脚本。改了 macOS 的 L10n.swift 后在仓库根目录运行
// `pnpm gen:linux-l10n`；`pnpm check:linux-l10n` 供提交前和 CI 自查。
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, '..', '..', '..');
const sourcePath = resolve(repoRoot, 'apps/macos/Sources/MarkLeaf/Services/L10n.swift');
const targetPath = resolve(repoRoot, 'apps/linux/markleaf/l10n/desktop-strings.json');
const check = process.argv.includes('--check');

const source = readFileSync(sourcePath, 'utf8');

// macOS 的语言代码到 Linux 的：键的顺序即输出顺序。
const TABLES = [
  ['japaneseTable', 'ja-JP'],
  ['zhHantTable', 'zh-Hant'],
  ['englishTable', 'en-US'],
];

const SIMPLE_ESCAPES = new Map([
  ['\\', '\\'],
  ['"', '"'],
  ["'", "'"],
  ['n', '\n'],
  ['r', '\r'],
  ['t', '\t'],
  ['0', '\0'],
]);

// ---- Swift 字面量读取 ----
// 表里只有普通的 "…" 字面量。遇到别的写法（原始字符串、插值、多行字符串）直接报错，
// 免得悄悄读出一个错的词条。

let index = 0;

function where() {
  const line = source.slice(0, index).split('\n').length;
  return `${relative(repoRoot, sourcePath)}:${line}`;
}

function skipTrivia() {
  for (;;) {
    while (/\s/.test(source[index] ?? '')) index++;
    if (source[index] === '/' && source[index + 1] === '/') {
      while (index < source.length && source[index] !== '\n') index++;
      continue;
    }
    return;
  }
}

function readSwiftString() {
  if (source[index] !== '"') throw new Error(`${where()}: 期望字符串字面量，实得 ${JSON.stringify(source.slice(index, index + 20))}`);
  index++;
  let out = '';
  for (;;) {
    const ch = source[index];
    if (ch === undefined || ch === '\n') throw new Error(`${where()}: 字符串字面量没有闭合`);
    if (ch === '"') {
      index++;
      return out;
    }
    if (ch !== '\\') {
      out += ch;
      index++;
      continue;
    }
    index++;
    const escape = source[index];
    if (escape === 'u' && source[index + 1] === '{') {
      index += 2;
      const end = source.indexOf('}', index);
      if (end < 0) throw new Error(`${where()}: \\u{…} 没有闭合`);
      const scalars = source.slice(index, end).trim().split(/\s+/).map((hex) => Number.parseInt(hex, 16));
      if (scalars.some((code) => !Number.isFinite(code) || code > 0x10ffff)) {
        throw new Error(`${where()}: 非法的 Unicode 标量`);
      }
      for (const code of scalars) out += String.fromCodePoint(code);
      index = end + 1;
      continue;
    }
    if (!SIMPLE_ESCAPES.has(escape)) throw new Error(`${where()}: 不支持的转义 \\${escape}`);
    out += SIMPLE_ESCAPES.get(escape);
    index++;
  }
}

function expect(character) {
  if (source[index] !== character) throw new Error(`${where()}: 期望 ${JSON.stringify(character)}，实得 ${JSON.stringify(source[index])}`);
  index++;
}

function extractTable(name) {
  const opener = `private static let ${name}: [String: String] = [`;
  const start = source.indexOf(opener);
  if (start < 0) throw new Error(`${relative(repoRoot, sourcePath)} 里找不到 ${name}`);
  index = start + opener.length;
  const entries = new Map();
  for (;;) {
    skipTrivia();
    if (source[index] === ']') break;
    const key = readSwiftString();
    skipTrivia();
    expect(':');
    skipTrivia();
    const value = readSwiftString();
    if (entries.has(key)) throw new Error(`${name} 有重复的键：${JSON.stringify(key)}`);
    entries.set(key, value);
    skipTrivia();
    if (source[index] === ',') index++;
  }
  return entries;
}

// ---- 生成 ----

function sortedEntries(map) {
  return [...map].sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0));
}

let output;
try {
  const languages = {};
  for (const [name, code] of TABLES) {
    languages[code] = Object.fromEntries(sortedEntries(extractTable(name)));
  }
  output = `${JSON.stringify({
    _source: relative(repoRoot, sourcePath),
    _generator: relative(repoRoot, fileURLToPath(import.meta.url)),
    languages,
  }, null, 1)}\n`;
} catch (error) {
  console.error(`[gen-l10n] FAIL ${error.message}`);
  process.exit(1);
}

const existing = existsSync(targetPath) ? readFileSync(targetPath, 'utf8') : null;
if (existing === output) {
  const counts = TABLES.map(([, code]) => `${code} ${Object.keys(JSON.parse(output).languages[code]).length}`).join(' / ');
  console.log(`[gen-l10n] 桌面字符串表已是最新（${counts} 条）`);
} else if (check) {
  console.error(`[gen-l10n] FAIL ${relative(repoRoot, targetPath)} 与 L10n.swift 不同步：运行 \`pnpm gen:linux-l10n\` 重新生成。`);
  process.exit(1);
} else {
  mkdirSync(dirname(targetPath), { recursive: true });
  writeFileSync(targetPath, output);
  console.log(`[gen-l10n] 已写入 ${relative(repoRoot, targetPath)}`);
}
