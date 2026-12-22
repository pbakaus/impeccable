// Replace one file's contents inside a built archive, keeping every other
// entry byte for byte (names, modes, timestamps, compressed data). The release
// workflow records the engine checksums after the archives were built on
// Linux, and the publish job runs on Windows, where rebuilding or re-zipping
// would lose Unix modes (the sh launcher's executable bit) and risk line
// endings (REN-2842). Patching in place sidesteps both.
//
// Zip: local headers are rewritten from the central directory; the replaced
// entries are stored deflated with a fresh CRC and no data descriptor; kept
// entries keep theirs. No ZIP64 or encryption (the build's archiver output
// uses neither at this size).
// Tar (gzip): ustar entries; the replaced entries get a new size and header
// checksum, and the data is padded to 512 bytes.

import zlib from 'node:zlib';

const crc32 = (buf) => zlib.crc32(buf) >>> 0;

function findEndOfCentralDirectory(buf) {
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 22 - 0xffff); i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) return i;
  }
  throw new Error('not a zip: no end of central directory');
}

/** [{ name, header (central record), localOffset }] in central-directory order. */
function readCentral(buf) {
  const eocd = findEndOfCentralDirectory(buf);
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  if (buf.readUInt16LE(eocd + 8) !== count || p === 0xffffffff) throw new Error('multi-disk or ZIP64 archives are not supported');
  const entries = [];
  for (let n = 0; n < count; n++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error('corrupt central directory');
    const nameLen = buf.readUInt16LE(p + 28);
    const extraLen = buf.readUInt16LE(p + 30);
    const commentLen = buf.readUInt16LE(p + 32);
    const size = 46 + nameLen + extraLen + commentLen;
    const header = Buffer.from(buf.subarray(p, p + size));
    entries.push({ name: buf.toString('utf8', p + 46, p + 46 + nameLen), header, localOffset: buf.readUInt32LE(p + 42) });
    p += size;
  }
  return entries;
}

/**
 * The local header, data and any data descriptor of one entry, raw. A
 * streaming writer (archiver) sets flag bit 3 and puts the CRC and sizes in a
 * descriptor after the data: 12 bytes, or 16 with its optional signature.
 */
function localRecord(buf, offset, compressedSize) {
  if (buf.readUInt32LE(offset) !== 0x04034b50) throw new Error('corrupt local header');
  const nameLen = buf.readUInt16LE(offset + 26);
  const extraLen = buf.readUInt16LE(offset + 28);
  let end = offset + 30 + nameLen + extraLen + compressedSize;
  if (buf.readUInt16LE(offset + 6) & 0x08) end += buf.readUInt32LE(end) === 0x08074b50 ? 16 : 12;
  return buf.subarray(offset, end);
}

/** Where an entry's data starts, inside its raw record. */
const dataStart = (record) => 30 + record.readUInt16LE(26) + record.readUInt16LE(28);

/**
 * A new zip where each entry `matches(name)` holds `contents`; every other
 * entry is copied raw. Throws when nothing matches. Returns { zip, replaced }.
 */
export function patchZip(input, matches, contents) {
  const data = Buffer.from(contents);
  const deflated = zlib.deflateRawSync(data, { level: 9 });
  const crc = crc32(data);
  const parts = [];
  const central = [];
  const replaced = [];
  let offset = 0;
  for (const e of readCentral(input)) {
    const header = e.header;
    let record;
    if (matches(e.name)) {
      const nameBytes = Buffer.from(e.name, 'utf8');
      const local = Buffer.alloc(30);
      local.writeUInt32LE(0x04034b50, 0);
      local.writeUInt16LE(header.readUInt16LE(6), 4); // version needed
      local.writeUInt16LE(header.readUInt16LE(8) & ~0x08, 6); // flags, no descriptor
      local.writeUInt16LE(8, 8); // deflate
      local.writeUInt16LE(header.readUInt16LE(12), 10); // time
      local.writeUInt16LE(header.readUInt16LE(14), 12); // date
      local.writeUInt32LE(crc, 14);
      local.writeUInt32LE(deflated.length, 18);
      local.writeUInt32LE(data.length, 22);
      local.writeUInt16LE(nameBytes.length, 26);
      local.writeUInt16LE(0, 28);
      record = Buffer.concat([local, nameBytes, deflated]);
      header.writeUInt16LE(header.readUInt16LE(8) & ~0x08, 8);
      header.writeUInt16LE(8, 10);
      header.writeUInt32LE(crc, 16);
      header.writeUInt32LE(deflated.length, 20);
      header.writeUInt32LE(data.length, 24);
      replaced.push(e.name);
    } else {
      record = localRecord(input, e.localOffset, header.readUInt32LE(20));
    }
    header.writeUInt32LE(offset, 42);
    parts.push(record);
    central.push(header);
    offset += record.length;
  }
  if (!replaced.length) throw new Error('no entry matched; nothing to patch');
  const cd = Buffer.concat(central);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(central.length, 8);
  eocd.writeUInt16LE(central.length, 10);
  eocd.writeUInt32LE(cd.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return { zip: Buffer.concat([...parts, cd, eocd]), replaced };
}

/** Names and Unix modes of a zip's entries, for checks. */
export function zipEntries(buf) {
  return readCentral(buf).map((e) => ({ name: e.name, mode: (e.header.readUInt32LE(38) >>> 16) & 0o7777 }));
}

/** One entry's contents. */
export function readZipEntry(buf, name) {
  const e = readCentral(buf).find((x) => x.name === name);
  if (!e) return null;
  const record = localRecord(buf, e.localOffset, e.header.readUInt32LE(20));
  const start = dataStart(record);
  const raw = record.subarray(start, start + e.header.readUInt32LE(20));
  return e.header.readUInt16LE(10) === 8 ? zlib.inflateRawSync(raw) : Buffer.from(raw);
}

function tarField(block, offset, length) {
  return block.toString('utf8', offset, offset + length).replace(/\0.*$/s, '');
}

function tarName(block) {
  const name = tarField(block, 0, 100);
  const prefix = block.toString('utf8', 257, 262) === 'ustar' ? tarField(block, 345, 155) : '';
  return prefix ? `${prefix}/${name}` : name;
}

function writeTarChecksum(header) {
  header.fill(0x20, 148, 156);
  let sum = 0;
  for (const b of header) sum += b;
  header.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148, 8, 'ascii');
}

/** Names, Unix modes and sizes of a .tgz's entries, for checks. */
export function tgzEntries(input) {
  const tar = zlib.gunzipSync(input);
  const entries = [];
  let p = 0;
  while (p + 512 <= tar.length) {
    const block = tar.subarray(p, p + 512);
    if (block.every((b) => b === 0)) break;
    const size = parseInt(tarField(block, 124, 12).trim() || '0', 8);
    const mode = parseInt(tarField(block, 100, 8).trim() || '0', 8) & 0o7777;
    const padded = Math.ceil(size / 512) * 512;
    entries.push({ name: tarName(block), mode, size });
    p += 512 + padded;
  }
  return entries;
}

/**
 * A new .tgz where each regular file `matches(name)` has Unix mode `mode`;
 * every other header and byte is kept. Returns { tgz, patched }.
 */
export function patchTgzMode(input, matches, mode) {
  const tar = zlib.gunzipSync(input);
  const modeField = `${(mode & 0o7777).toString(8).padStart(6, '0')} \0`;
  const out = [];
  const patched = [];
  let p = 0;
  while (p + 512 <= tar.length) {
    const block = tar.subarray(p, p + 512);
    if (block.every((b) => b === 0)) {
      out.push(tar.subarray(p));
      break;
    }
    const size = parseInt(tarField(block, 124, 12).trim() || '0', 8);
    const padded = Math.ceil(size / 512) * 512;
    const type = String.fromCharCode(block[156] || 48);
    const name = tarName(block);
    if ((type === '0' || type === '\0') && matches(name)) {
      const header = Buffer.from(block);
      header.write(modeField, 100, 8, 'ascii');
      writeTarChecksum(header);
      out.push(header, tar.subarray(p + 512, p + 512 + padded));
      patched.push(name);
    } else {
      out.push(tar.subarray(p, p + 512 + padded));
    }
    p += 512 + padded;
  }
  if (!patched.length) throw new Error('no entry matched; nothing to patch');
  return { tgz: zlib.gzipSync(Buffer.concat(out), { level: 9 }), patched };
}

/**
 * A new .tgz where each regular file `matches(name)` holds `contents`; every
 * other header and block is kept. Returns { tgz, replaced }.
 */
export function patchTgz(input, matches, contents) {
  const tar = zlib.gunzipSync(input);
  const data = Buffer.from(contents);
  const out = [];
  const replaced = [];
  let p = 0;
  while (p + 512 <= tar.length) {
    const block = tar.subarray(p, p + 512);
    if (block.every((b) => b === 0)) {
      out.push(tar.subarray(p));
      break;
    }
    const size = parseInt(tarField(block, 124, 12).trim() || '0', 8);
    const padded = Math.ceil(size / 512) * 512;
    const type = String.fromCharCode(block[156] || 48);
    const name = tarName(block);
    if ((type === '0' || type === '\0') && matches(name)) {
      const header = Buffer.from(block);
      header.write(`${data.length.toString(8).padStart(11, '0')}\0`, 124, 12, 'ascii');
      writeTarChecksum(header);
      const body = Buffer.alloc(Math.ceil(data.length / 512) * 512);
      data.copy(body);
      out.push(header, body);
      replaced.push(name);
    } else {
      out.push(tar.subarray(p, p + 512 + padded));
    }
    p += 512 + padded;
  }
  if (!replaced.length) throw new Error('no entry matched; nothing to patch');
  return { tgz: zlib.gzipSync(Buffer.concat(out), { level: 9 }), replaced };
}
