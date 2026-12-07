#!/usr/bin/env node
// 生成可选字体测试用的二进制样本：zip/ 下按 zip-cases.json 的 build 配方拼出的归档，
// fonts/ 下按 font-cases.json 的 kind 拼出的最小字体。期望值写在各 JSON 里。
//
//   node tests/fixtures/optional-fonts/build.mjs           写入样本
//   node tests/fixtures/optional-fonts/build.mjs --check   只比对，不一致时以非零退出
//
// 样本入库，三端的测试直接读文件，不需要 Node。不用系统的 zip 工具拼：它们写出的
// 非 ASCII 名字一定是 UTF-8 并带标志，复现不了「GBK 名、没有标志」的 1.7.2 汇文/朝华包。
import { crc32, deflateRawSync } from 'node:zlib';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const check = process.argv.includes('--check');

const LOCAL_SIGNATURE = 0x04034b50; // PK\x03\x04
const CENTRAL_SIGNATURE = 0x02014b50; // PK\x01\x02
const END_SIGNATURE = 0x06054b50; // PK\x05\x06
const LOCAL_HEADER_BYTES = 30;
const CENTRAL_HEADER_BYTES = 46;
const END_RECORD_BYTES = 22;
const FLAG_UTF8 = 0x0800;
const FLAG_ENCRYPTED = 0x0001;

const readJson = (name) => JSON.parse(readFileSync(join(here, name), 'utf8'));

function u16At(buffer, offset) { return buffer.readUInt16LE(offset); }
function put16(buffer, offset, value) { buffer.writeUInt16LE(value & 0xffff, offset); }
function put32(buffer, offset, value) { buffer.writeUInt32LE(value >>> 0, offset); }

function buildZip(spec) {
  if (spec.rawHex) return Buffer.from(spec.rawHex, 'hex');
  const entries = (spec.entries ?? []).map((entry) => {
    const data = Buffer.from(entry.data ?? '', 'utf8');
    const name = entry.nameHex ? Buffer.from(entry.nameHex, 'hex') : Buffer.from(entry.name, 'utf8');
    const method = typeof entry.method === 'number' ? entry.method : entry.method === 'deflate' ? 8 : 0;
    let stored = method === 8 ? deflateRawSync(data) : data;
    if (entry.cutDeflate) stored = stored.subarray(0, stored.length - 3);
    return {
      ...entry,
      data,
      name,
      method,
      stored,
      checksum: entry.directory ? 0 : crc32(data),
      flags: (entry.flagged === false ? 0 : FLAG_UTF8) | (entry.encrypted ? FLAG_ENCRYPTED : 0),
      localExtra: Buffer.from(entry.localExtra ?? '', 'hex'),
      centralExtra: Buffer.from(entry.centralExtra ?? entry.localExtra ?? '', 'hex'),
    };
  });

  const local = [];
  const central = [];
  const body = [];
  const offsets = [];
  let length = 0;
  const push = (bytes) => { body.push(bytes); length += bytes.length; };

  for (const entry of entries) {
    const header = Buffer.alloc(LOCAL_HEADER_BYTES);
    put32(header, 0, LOCAL_SIGNATURE);
    put16(header, 4, 20); // version needed
    put16(header, 6, entry.flags);
    put16(header, 8, entry.method);
    put16(header, 10, 0); // time
    put16(header, 12, 0x21); // date: 1980-01-01
    put32(header, 14, entry.checksum);
    put32(header, 18, entry.stored.length);
    put32(header, 22, entry.data.length);
    put16(header, 26, entry.name.length);
    put16(header, 28, entry.localExtra.length);
    offsets.push(length);
    local.push({ start: length, data: length + LOCAL_HEADER_BYTES + entry.name.length + entry.localExtra.length });
    push(header); push(entry.name); push(entry.localExtra); push(entry.stored);
  }

  const directoryStart = length;
  for (const [index, entry] of entries.entries()) {
    const record = Buffer.alloc(CENTRAL_HEADER_BYTES);
    put32(record, 0, CENTRAL_SIGNATURE);
    put16(record, 4, 0x001f); // version made by: MS-DOS 3.1，与汇文/朝华包相同
    put16(record, 6, 20); // version needed
    put16(record, 8, entry.flags);
    put16(record, 10, entry.method);
    put16(record, 12, 0);
    put16(record, 14, 0x21);
    put32(record, 16, entry.checksum);
    put32(record, 20, entry.stored.length);
    put32(record, 24, entry.data.length);
    put16(record, 28, entry.name.length);
    put16(record, 30, entry.centralExtra.length);
    put16(record, 32, 0); // comment length
    put16(record, 34, 0); // disk number start
    put16(record, 36, 0); // internal attributes
    put32(record, 38, entry.directory ? 0x10 : 0x20); // external attributes
    put32(record, 42, offsets[index]);
    central.push(length);
    push(record); push(entry.name); push(entry.centralExtra);
  }
  const directorySize = length - directoryStart;

  const comment = spec.commentHex ? Buffer.from(spec.commentHex, 'hex') : Buffer.alloc(0);
  const end = Buffer.alloc(END_RECORD_BYTES);
  put32(end, 0, END_SIGNATURE);
  put16(end, 4, spec.multiVolume ? 1 : 0); // this disk
  put16(end, 6, spec.multiVolume ? 1 : 0); // disk with the central directory
  put16(end, 8, entries.length);
  put16(end, 10, entries.length);
  put32(end, 12, directorySize);
  put32(end, 16, directoryStart);
  put16(end, 20, comment.length);
  const endOffset = length;
  push(end); push(comment);

  let buffer = Buffer.concat(body);
  const add32 = (offset, delta) => put32(buffer, offset, (buffer.readUInt32LE(offset) + delta) >>> 0);
  const add16 = (offset, delta) => put16(buffer, offset, buffer.readUInt16LE(offset) + delta);
  switch (spec.patch) {
    case undefined:
      break;
    case 'drop-tail':
      buffer = buffer.subarray(0, buffer.length - 3);
      break;
    case 'oversized-compressed-size':
      add32(central[0] + 20, 64);
      break;
    case 'huge-compressed-size':
      add32(central[0] + 20, 1000);
      break;
    case 'bad-local-signature':
      put32(buffer, local[0].start, 0);
      break;
    case 'bad-central-signature':
      put32(buffer, central[0], 0);
      break;
    case 'oversized-directory':
      add32(endOffset + 12, 1);
      break;
    case 'undersized-directory':
      add32(endOffset + 12, -1);
      break;
    case 'zip64-entry-size':
      put32(buffer, central[0] + 24, 0xffffffff);
      break;
    case 'zip64-end-record':
      put16(buffer, endOffset + 8, 0xffff);
      put16(buffer, endOffset + 10, 0xffff);
      break;
    case 'crc-plus-one':
      add32(local[0].start + 14, 1);
      add32(central[0] + 16, 1);
      break;
    case 'size-plus-one':
      add32(local[0].start + 22, 1);
      add32(central[0] + 24, 1);
      break;
    case 'garble-deflate': {
      if (entries[0].method !== 8) throw new Error('garble-deflate 只能用在 Deflate 条目上');
      // 第一个字节留着：那是 Deflate 块头，改掉它只是让解压一开始就报错
      buffer.fill(0xff, local[0].data + 1, local[0].data + entries[0].stored.length);
      break;
    }
    default:
      throw new Error(`未知的 patch：${spec.patch}`);
  }
  return buffer;
}

/** 只有 sfnt 头和 name 表的最小字体，够读到 PostScript 名称（nameID 6）。 */
function buildFont(kind) {
  const macRoman = (text) => Buffer.from(text, 'latin1');
  const utf16 = (text) => Buffer.from(text, 'utf16le').swap16();
  const withNameTable = (version, records, { pad = 0, nameId = 6 } = {}) => {
    const strings = records.map((record) => (record.platform === 3 ? utf16(record.text) : macRoman(record.text)));
    const tableLength = 6 + records.length * 12 + strings.reduce((sum, item) => sum + item.length, 0);
    const nameOffset = 12 + 16 + pad;
    const file = Buffer.alloc(nameOffset + tableLength);
    file.writeUInt32BE(version, 0);
    file.writeUInt16BE(1, 4); // numTables
    file.writeUInt16BE(16, 6); // searchRange
    file.writeUInt32BE(0x6e616d65, 12); // 'name'
    file.writeUInt32BE(nameOffset, 20);
    file.writeUInt32BE(tableLength, 24);
    file.writeUInt16BE(records.length, nameOffset + 2);
    file.writeUInt16BE(6 + records.length * 12, nameOffset + 4); // stringOffset
    let stringOffset = 0;
    records.forEach((record, index) => {
      const at = nameOffset + 6 + index * 12;
      file.writeUInt16BE(record.platform, at);
      file.writeUInt16BE(record.platform === 3 ? 3 : 0, at + 2); // encoding
      file.writeUInt16BE(record.platform === 3 ? 0x409 : 0, at + 4); // language
      file.writeUInt16BE(nameId, at + 6);
      file.writeUInt16BE(strings[index].length, at + 8);
      file.writeUInt16BE(stringOffset, at + 10);
      stringOffset += strings[index].length;
    });
    let cursor = nameOffset + 6 + records.length * 12;
    for (const item of strings) { item.copy(file, cursor); cursor += item.length; }
    return file;
  };
  const windows = (text) => ({ platform: 3, text });
  const macintosh = (text) => ({ platform: 1, text });
  switch (kind) {
    case 'windows-and-macintosh':
      return withNameTable(0x00010000, [windows('AlphaTest'), macintosh('AlphaTest')]);
    case 'macintosh-only':
      return withNameTable(0x00010000, [macintosh('MacOnlyName')]);
    case 'padded':
      return withNameTable(0x00010000, [windows('PaddedName'), macintosh('PaddedName')], { pad: 256 });
    case 'cff':
      return withNameTable(0x4f54544f, [windows('CffName')]); // 'OTTO'
    case 'no-name-id-6':
      return withNameTable(0x00010000, [windows('FullNameOnly')], { nameId: 4 });
    case 'truncated': {
      // 表目录说有 name 表，文件却到表目录就结束了
      const file = Buffer.alloc(12 + 16);
      file.writeUInt32BE(0x00010000, 0);
      file.writeUInt16BE(1, 4);
      file.writeUInt16BE(16, 6);
      file.writeUInt32BE(0x6e616d65, 12);
      file.writeUInt32BE(28, 20);
      return file;
    }
    case 'not-a-font':
      return Buffer.from('this is not a font file at all', 'utf8');
    default:
      throw new Error(`未知的字体样本 kind：${kind}`);
  }
}

/** 名字给的是十六进制字节时，核对它确实是 name 的 GBK 编码，免得样本和期望各说各话。 */
function verifyGbkNames() {
  let decoder;
  try { decoder = new TextDecoder('gbk', { fatal: true }); } catch { return; } // 没有 GBK 解码器的 Node 跳过
  const cases = readJson('zip-cases.json').cases;
  for (const testCase of cases) {
    for (const entry of testCase.build?.entries ?? []) {
      if (!entry.nameHex || entry.name === '?') continue;
      const decoded = decoder.decode(Buffer.from(entry.nameHex, 'hex'));
      if (decoded !== entry.name) throw new Error(`${testCase.name}: ${entry.nameHex} 用 GBK 解出来是「${decoded}」，不是「${entry.name}」`);
    }
  }
}

const outputs = [];
for (const testCase of readJson('zip-cases.json').cases) {
  outputs.push([join(here, 'zip', `${testCase.name}.zip`), buildZip(testCase.build)]);
}
for (const fontCase of readJson('font-cases.json').cases) {
  outputs.push([join(here, 'fonts', fontCase.file), buildFont(fontCase.kind)]);
}
verifyGbkNames();

let stale = 0;
for (const [path, expected] of outputs) {
  let existing = null;
  try { existing = readFileSync(path); } catch (error) { if (error.code !== 'ENOENT') throw error; }
  if (existing && existing.equals(expected)) continue;
  stale += 1;
  console.log(`${check ? 'differs     ' : 'generated   '} ${path.slice(here.length + 1)}`);
  if (!check) {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, expected);
  }
}
if (check && stale > 0) {
  console.error(`${stale} 个样本与用例不一致：运行 node tests/fixtures/optional-fonts/build.mjs`);
  process.exit(1);
}
console.log(check ? `${outputs.length} 个样本与用例一致。` : `已生成 ${outputs.length} 个样本。`);
