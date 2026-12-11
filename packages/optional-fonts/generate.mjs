#!/usr/bin/env node
// 由三端共用的字体包清单 catalog.json 生成 macOS、Windows、安卓各自的目录代码。
//
//   node packages/optional-fonts/generate.mjs           写入三份生成文件
//   node packages/optional-fonts/generate.mjs --check   只比对：有不一致时以非零退出
//
// 生成文件入库，构建不依赖这个脚本（Windows 构建机上不一定有 Node）。改了清单就在
// 仓库根目录运行 `pnpm gen:optional-fonts`；`pnpm check:optional-fonts` 供提交前和 CI 自查。
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, '..', '..');
const catalogPath = resolve(here, 'catalog.json');
const check = process.argv.includes('--check');

const catalog = JSON.parse(readFileSync(catalogPath, 'utf8'));

// ---- 清单自检：形状不对的清单不生成，免得错误散到三份代码里才发现 ----

const problems = [];
const fail = (message) => problems.push(message);

function requireString(value, where) {
  if (typeof value !== 'string' || value.trim() === '') fail(`${where} 必须是非空字符串`);
  return value;
}

function commentLines(value, where) {
  if (value === undefined) return [];
  const lines = Array.isArray(value) ? value : [value];
  lines.forEach((line, index) => requireString(line, `${where}[${index}]`));
  return lines;
}

requireString(catalog.releaseTag, 'releaseTag');
if (!/^[0-9]+(\.[0-9]+)*$/.test(catalog.releaseTag ?? '')) fail(`releaseTag 只能是数字和点：${catalog.releaseTag}`);
if (!Array.isArray(catalog.packs) || catalog.packs.length === 0) fail('packs 不能为空');

const seenPackIds = new Set();
catalog.packs.forEach((pack, packIndex) => {
  const at = `packs[${packIndex}]`;
  requireString(pack.id, `${at}.id`);
  if (seenPackIds.has(pack.id)) fail(`字体包 id 重复：${pack.id}`);
  seenPackIds.add(pack.id);
  requireString(pack.styleId, `${at}.styleId`);
  requireString(pack.displayName, `${at}.displayName`);
  const asset = requireString(pack.assetName, `${at}.assetName`);
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(asset)) fail(`${at}.assetName 只能是文件名，不能带路径：${asset}`);
  const sha = requireString(pack.sha256, `${at}.sha256`);
  if (!/^[0-9a-f]{64}$/.test(sha)) fail(`${at}.sha256 必须是 64 位小写十六进制：${sha}`);
  commentLines(pack.comment, `${at}.comment`);
  if (pack.unavailableReason !== undefined) requireString(pack.unavailableReason, `${at}.unavailableReason`);

  if (pack.license !== undefined) {
    const license = pack.license;
    requireString(license.name, `${at}.license.name`);
    const url = requireString(license.url, `${at}.license.url`);
    if (!/^https?:\/\/\S+$/.test(url)) fail(`${at}.license.url 必须是 http(s) 地址：${url}`);
    if (license.fileName !== null && license.fileName !== undefined) {
      const name = requireString(license.fileName, `${at}.license.fileName`);
      if (/[\\/]/.test(name)) fail(`${at}.license.fileName 只能是文件名：${name}`);
    }
  }

  if (!Array.isArray(pack.files) || pack.files.length === 0) fail(`${at}.files 不能为空`);
  const seenFiles = new Set();
  pack.files.forEach((file, fileIndex) => {
    const fat = `${at}.files[${fileIndex}]`;
    requireString(file.displayName, `${fat}.displayName`);
    const fileName = requireString(file.fileName, `${fat}.fileName`);
    if (fileName !== fileName.trim() || /[\\/]/.test(fileName)) fail(`${fat}.fileName 只能是文件名：${fileName}`);
    if (seenFiles.has(fileName.toLowerCase())) fail(`${at} 里文件名重复：${fileName}`);
    seenFiles.add(fileName.toLowerCase());
    if (!/^[^.].*\.(ttf|otf|ttc|otc)$/i.test(fileName)) fail(`${fat}.fileName 不是字体文件的扩展名：${fileName}`);
    if (!Array.isArray(file.postScriptNames) || file.postScriptNames.length === 0) {
      fail(`${fat}.postScriptNames 至少要有一个`);
    } else {
      file.postScriptNames.forEach((name, index) => requireString(name, `${fat}.postScriptNames[${index}]`));
      // 安卓的清单每个字体文件只记一个名称；超过一个时不能悄悄丢掉后面的
      if (file.postScriptNames.length !== 1) fail(`${fat}.postScriptNames 现在只能有一个（安卓侧的清单按单个名称比对）`);
    }
    commentLines(file.comment, `${fat}.comment`);
    if (file.css !== undefined) {
      const css = file.css;
      if (!Array.isArray(css.families) || css.families.length === 0) {
        fail(`${fat}.css.families 至少要有一个字体族名`);
      } else {
        css.families.forEach((family, index) => requireString(family, `${fat}.css.families[${index}]`));
      }
      if (css.weight !== undefined && !/^(normal|bold|[1-9]00)$/.test(css.weight)) fail(`${fat}.css.weight 不是合法的字重：${css.weight}`);
      if (css.style !== undefined && !/^(normal|italic|oblique)$/.test(css.style)) fail(`${fat}.css.style 不是合法的字形：${css.style}`);
    }
  });
});

if (problems.length > 0) {
  console.error(`catalog.json 有 ${problems.length} 处问题：`);
  for (const problem of problems) console.error(`  - ${problem}`);
  process.exit(1);
}

// ---- 各语言的字符串字面量 ----

const literal = (text) => JSON.stringify(text); // Swift、C# 的字符串字面量与 JSON 兼容
// Kotlin 还把 $ 当字符串模板的开头；JSON.stringify 已经转义了反斜杠和引号
const kotlinLiteral = (text) => JSON.stringify(text).replaceAll('$', '\\$');

/** 清单里的说明段落在生成代码里变成行注释，三端读到的是同一段话。 */
function blockComment(lines, indent, prefix) {
  return lines.map((line) => `${indent}${prefix} ${line}`);
}

// ---- macOS ----

function renderSwift() {
  const out = [];
  out.push('import Foundation');
  out.push('');
  out.push(...generatedNotice('//', 'OptionalFontCatalog+Generated.swift'));
  out.push('');
  out.push('extension OptionalFontCatalog {');
  out.push('    /// 字体包资产所在的 Release。');
  out.push(`    static let releaseTag = ${literal(catalog.releaseTag)}`);
  out.push('');
  out.push('    static let packs: [OptionalFontPack] = [');
  catalog.packs.forEach((pack, index) => {
    out.push(...blockComment(pack.comment ?? [], '        ', '//'));
    out.push('        OptionalFontPack(');
    out.push(`            id: ${literal(pack.id)},`);
    out.push(`            styleID: ${literal(pack.styleId)},`);
    out.push(`            displayName: ${literal(pack.displayName)},`);
    out.push(`            assetName: ${literal(pack.assetName)},`);
    out.push(`            sha256: ${literal(pack.sha256)},`);
    out.push(`            licenseName: ${pack.license ? literal(pack.license.name) : 'nil'},`);
    out.push(`            licenseURL: ${pack.license ? `URL(string: ${literal(pack.license.url)})!` : 'nil'},`);
    out.push(`            licenseFileName: ${pack.license?.fileName ? literal(pack.license.fileName) : 'nil'},`);
    if (pack.unavailableReason !== undefined) {
      out.push(`            unavailableReason: ${literal(pack.unavailableReason)},`);
    }
    out.push('            files: [');
    pack.files.forEach((file) => {
      out.push(...blockComment(file.comment ?? [], '                ', '//'));
      const names = file.postScriptNames.map(literal).join(', ');
      out.push(`                OptionalFontFile(displayName: ${literal(file.displayName)}, fileName: ${literal(file.fileName)}, postScriptNames: [${names}]),`);
    });
    out.push('            ]');
    out.push(index === catalog.packs.length - 1 ? '        )' : '        ),');
  });
  out.push('    ]');
  out.push('}');
  out.push('');
  return out.join('\n');
}

// ---- 安卓 ----

function renderKotlin() {
  const out = [];
  out.push('package com.markleaf.app.fonts');
  out.push('');
  out.push(...generatedNotice('//', 'OptionalFontCatalogGenerated.kt'));
  out.push('');
  out.push('/** 三端共用的字体包清单在安卓一侧的落地，内容见 OptionalFontCatalog.Pack。 */');
  out.push(`internal const val GENERATED_OPTIONAL_FONT_RELEASE_TAG: String = ${kotlinLiteral(catalog.releaseTag)}`);
  out.push('');
  out.push('internal val generatedOptionalFontPacks: List<OptionalFontCatalog.Pack> = listOf(');
  catalog.packs.forEach((pack) => {
    out.push(...blockComment(pack.comment ?? [], '    ', '//'));
    out.push('    OptionalFontCatalog.Pack(');
    out.push(`        id = ${kotlinLiteral(pack.id)},`);
    out.push(`        styleId = ${kotlinLiteral(pack.styleId)},`);
    out.push(`        displayName = ${kotlinLiteral(pack.displayName)},`);
    out.push(`        assetName = ${kotlinLiteral(pack.assetName)},`);
    out.push(`        sha256 = ${kotlinLiteral(pack.sha256)},`);
    out.push(`        licenseName = ${pack.license ? kotlinLiteral(pack.license.name) : 'null'},`);
    out.push(`        licenseUrl = ${pack.license ? kotlinLiteral(pack.license.url) : 'null'},`);
    out.push(`        licenseFileName = ${pack.license?.fileName ? kotlinLiteral(pack.license.fileName) : 'null'},`);
    if (pack.unavailableReason !== undefined) {
      out.push(`        unavailableReason = ${kotlinLiteral(pack.unavailableReason)},`);
    }
    out.push('        files = listOf(');
    pack.files.forEach((file) => {
      out.push(...blockComment(file.comment ?? [], '            ', '//'));
      const css = file.css;
      const families = css ? `, families = listOf(${css.families.map(kotlinLiteral).join(', ')})` : '';
      const weight = css?.weight !== undefined ? `, weight = ${kotlinLiteral(css.weight)}` : '';
      const style = css?.style !== undefined ? `, style = ${kotlinLiteral(css.style)}` : '';
      out.push(`            OptionalFontCatalog.FontFile(${kotlinLiteral(file.displayName)}, ${kotlinLiteral(file.fileName)}, ${kotlinLiteral(file.postScriptNames[0])}${families}${weight}${style}),`);
    });
    out.push('        ),');
    out.push('    ),');
  });
  out.push(')');
  out.push('');
  return out.join('\n');
}

// ---- Windows ----

function renderCSharp() {
  const out = [];
  out.push('namespace MarkLeaf.Services.OptionalFonts;');
  out.push('');
  out.push(...generatedNotice('//', 'OptionalFontCatalog.Generated.cs'));
  out.push('');
  out.push('internal static partial class OptionalFontCatalog');
  out.push('{');
  out.push('    /// <summary>字体包资产所在的 Release。</summary>');
  out.push(`    public const string ReleaseTag = ${literal(catalog.releaseTag)};`);
  out.push('');
  out.push('    public static readonly IReadOnlyList<OptionalFontPack> Packs =');
  out.push('    [');
  catalog.packs.forEach((pack, index) => {
    out.push(...blockComment(pack.comment ?? [], '        ', '//'));
    const license = pack.license
      ? `new OptionalFontLicense(${literal(pack.license.name)}, ${literal(pack.license.url)}, ${pack.license.fileName ? literal(pack.license.fileName) : 'null'})`
      : 'null';
    out.push(`        new OptionalFontPack(${literal(pack.id)}, ${literal(pack.styleId)}, ${literal(pack.displayName)}, ${literal(pack.assetName)},`);
    out.push(`            ${literal(pack.sha256)}, ${license},`);
    out.push('            [');
    pack.files.forEach((file) => {
      out.push(...blockComment(file.comment ?? [], '                ', '//'));
      const names = file.postScriptNames.map(literal).join(', ');
      out.push(`                new OptionalFontFile(${literal(file.displayName)}, ${literal(file.fileName)}, [${names}]),`);
    });
    out.push('            ]' + (pack.unavailableReason !== undefined ? `, ${literal(pack.unavailableReason)}` : '') + (index === catalog.packs.length - 1 ? ')' : '),'));
  });
  out.push('    ];');
  out.push('}');
  out.push('');
  return out.join('\n');
}

// ---- Linux ----

function renderRust() {
  const option = (value) => value == null ? 'None' : `Some(${literal(value)})`;
  const out = [
    ...generatedNotice('//', 'catalog_generated.rs'),
    '',
    'use crate::fonts::{Face, FontFile, License, Pack};',
    '',
    `pub const RELEASE_TAG: &str = ${literal(catalog.releaseTag)};`,
    '',
    'pub const PACKS: &[Pack] = &[',
  ];
  for (const pack of catalog.packs) {
    out.push('    Pack {');
    for (const [key, value] of [
      ['id', pack.id], ['style_id', pack.styleId], ['display_name', pack.displayName],
      ['asset_name', pack.assetName], ['sha256', pack.sha256],
    ]) {
      out.push(`        ${key}: ${literal(value)},`);
    }
    const license = pack.license;
    out.push(license ? '        license: Some(License {' : '        license: None,');
    if (license) {
      out.push(`            name: ${literal(license.name)},`);
      out.push(`            url: ${literal(license.url)},`);
      out.push(`            file_name: ${option(license.fileName)},`);
      out.push('        }),');
    }
    out.push(`        unavailable_reason: ${option(pack.unavailableReason)},`);
    out.push('        files: &[');
    for (const file of pack.files) {
      out.push('            FontFile {');
      out.push(`                name: ${literal(file.fileName)},`);
      out.push(`                postscript: ${literal(file.postScriptNames[0])},`);
      const css = file.css;
      out.push(css ? '                face: Some(Face {' : '                face: None,');
      if (css) {
        out.push(`                    families: &[${css.families.map(literal).join(', ')}],`);
        out.push(`                    weight: ${literal(css.weight ?? 'normal')},`);
        out.push(`                    style: ${literal(css.style ?? 'normal')},`);
        out.push('                }),');
      }
      out.push('            },');
    }
    out.push('        ],', '    },');
  }
  out.push('];', '');
  return out.join('\n');
}

function generatedNotice(prefix, fileName) {
  return [
    `${prefix} 由 packages/optional-fonts/generate.mjs 生成，请勿手改（${fileName}）。`,
    `${prefix} 源文件是三端共用的 packages/optional-fonts/catalog.json；改完在仓库根目录运行`,
    `${prefix} \`pnpm gen:optional-fonts\` 重新生成，\`pnpm check:optional-fonts\` 只比对。`,
  ];
}

const targets = [
  ['apps/linux/markleaf/src/fonts/catalog_generated.rs', renderRust],
  ['apps/macos/Sources/MarkLeaf/Services/OptionalFontCatalog+Generated.swift', renderSwift],
  ['apps/android/app/src/main/java/com/markleaf/app/fonts/OptionalFontCatalogGenerated.kt', renderKotlin],
  ['apps/windows/MarkLeaf/Services/OptionalFonts/OptionalFontCatalog.Generated.cs', renderCSharp],
];

let stale = 0;
for (const [relativePath, render] of targets) {
  const targetPath = resolve(repoRoot, relativePath);
  const expected = render();
  // .gitattributes 让 .cs 在 Windows 上按 CRLF 签出，比对时只看内容
  let current = '';
  try { current = readFileSync(targetPath, 'utf8'); } catch (error) { if (error.code !== 'ENOENT') throw error; }
  current = current.replaceAll('\r\n', '\n');
  if (current === expected) {
    console.log(`up to date  ${relativePath}`);
    continue;
  }
  stale += 1;
  if (check) {
    console.error(`out of date  ${relativePath}`);
    continue;
  }
  mkdirSync(dirname(targetPath), { recursive: true });
  writeFileSync(targetPath, expected);
  console.log(`regenerated  ${relativePath}`);
}

if (stale > 0) {
  if (check) {
    console.error(`${stale} 份生成文件与 catalog.json 不一致：运行 pnpm gen:optional-fonts`);
    process.exit(1);
  }
  console.log(`已重新生成 ${stale} 份文件。`);
}
