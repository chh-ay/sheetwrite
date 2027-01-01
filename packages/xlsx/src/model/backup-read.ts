/*
 * Reading files out of an Excel data model part, `xl/model/item.data`: the
 * Analysis Services backup that `container.ts` writes ([MS-XLDM] 2.1).
 *
 * - The header (2.1.1) is UTF-16LE; its `m_cbOffsetHeader` and `DataSize`
 *   give where the virtual directory (2.1.3) starts and its size.
 * - The directory lists each stored file by storage name, offset and size;
 *   the backup log (2.1.2.3), the last file, gives each storage name's path.
 * - A file other than the partitions list and the log is stored in blocks,
 *   each with a 2-byte size and a 2-byte stored size; a block whose stored
 *   size is smaller is compressed with plain LZ77 ([MS-XLDM] 2.7.5, [MS-XCA]
 *   2.4). Each stored file ends with a 4-byte CRC marker (2.1.2.2.1.1).
 *
 * Any offset or size outside the part makes the file unreadable: the reader
 * returns undefined and the caller reports it.
 */

const UTF16 = new TextDecoder("utf-16le");
const BLOCK_HEADER_SIZE = 4;
const CRC_SIZE = 4;
/** 2.1: the header fills the first page. */
const HEADER_SIZE = 4096;
/** [MS-XCA] 2.4.4: the 32 flag bits that say whether each next item is a literal or a match. */
const FLAG_BITS = 32;
/** [MS-XCA] 2.4.4: a match is at least 3 bytes; these mark a longer length stored after it. */
const MIN_MATCH = 3;
const SHORT_LENGTH_MAX = 7;
const NIBBLE_LENGTH_MAX = 15;
const BYTE_LENGTH_MAX = 255;
const LONG_LENGTH_BIAS = 22;

/**
 * The server root that file paths in the log start with (2.1.2.3.1). It is a
 * folder on the machine that wrote the backup, so a fixed one is written.
 */
export const MODEL_SERVER_ROOT = "\\\\?\\C:\\Sheetwrite\\VertiPaq";

class UnreadableBackup extends Error {}

function check(condition: boolean): asserts condition {
  if (!condition) throw new UnreadableBackup();
}

/**
 * [MS-XCA] 2.4.4, plain LZ77 decompression of `source` into exactly
 * `size` bytes.
 */
export function decompressPlainLz77(source: Uint8Array, size: number): Uint8Array {
  const output = new Uint8Array(size);
  const view = new DataView(source.buffer, source.byteOffset, source.byteLength);
  let written = 0;
  let position = 0;
  let flags = 0;
  let flag_count = 0;
  let last_half_byte = -1;
  const byte_at = (index: number): number => {
    check(index < source.length);
    return source[index] ?? 0;
  };
  const u16 = (index: number): number => {
    check(index + 2 <= source.length);
    return view.getUint16(index, true);
  };
  while (written < size) {
    if (flag_count === 0) {
      check(position + 4 <= source.length);
      flags = view.getUint32(position, true);
      position += 4;
      flag_count = FLAG_BITS;
    }
    flag_count -= 1;
    if ((flags & (1 << flag_count)) === 0) {
      output[written] = byte_at(position);
      written += 1;
      position += 1;
      continue;
    }
    const match = u16(position);
    position += 2;
    const offset = Math.floor(match / 8) + 1;
    let length = match % 8;
    if (length === SHORT_LENGTH_MAX) {
      if (last_half_byte < 0) {
        length = byte_at(position) % 16;
        last_half_byte = position;
        position += 1;
      } else {
        length = Math.floor(byte_at(last_half_byte) / 16);
        last_half_byte = -1;
      }
      if (length === NIBBLE_LENGTH_MAX) {
        length = byte_at(position);
        position += 1;
        if (length === BYTE_LENGTH_MAX) {
          length = u16(position);
          position += 2;
          if (length === 0) {
            check(position + 4 <= source.length);
            length = view.getUint32(position, true);
            position += 4;
          }
          check(length >= LONG_LENGTH_BIAS);
          length -= LONG_LENGTH_BIAS;
        }
        length += NIBBLE_LENGTH_MAX;
      }
      length += SHORT_LENGTH_MAX;
    }
    length += MIN_MATCH;
    check(offset <= written && written + length <= size);
    // A match can overlap the bytes it writes, so it is copied byte by byte.
    for (let copied = 0; copied < length; copied += 1) {
      output[written] = output[written - offset] ?? 0;
      written += 1;
    }
  }
  return output;
}

/** The content of a stored file, `stored` without its CRC marker. */
function unpack_blocks(stored: Uint8Array): Uint8Array {
  const view = new DataView(stored.buffer, stored.byteOffset, stored.byteLength);
  const blocks: Uint8Array[] = [];
  let total = 0;
  for (let position = 0; position < stored.length;) {
    check(position + BLOCK_HEADER_SIZE <= stored.length);
    const size = view.getUint16(position, true);
    const stored_size = view.getUint16(position + 2, true);
    position += BLOCK_HEADER_SIZE;
    check(position + stored_size <= stored.length && stored_size <= size);
    const payload = stored.subarray(position, position + stored_size);
    blocks.push(stored_size === size ? payload : decompressPlainLz77(payload, size));
    total += size;
    position += stored_size;
  }
  const content = new Uint8Array(total);
  let offset = 0;
  for (const block of blocks) {
    content.set(block, offset);
    offset += block.length;
  }
  return content;
}

function element_text(xml: string, name: string): string | undefined {
  return new RegExp(`<${name}>([^<]*)</${name}>`, "u").exec(xml)?.[1];
}

function whole_number(text: string | undefined): number {
  check(text !== undefined && /^\d+$/u.test(text));
  return Number(text);
}

function unescape_text(value: string): string {
  return value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&amp;", "&");
}

/**
 * The content of the first file of the backup in `part` whose path, with `\`
 * separators, `wanted` accepts; undefined when the part has none or cannot
 * be read. `maxBytes` bounds the file's size.
 */
export function readBackupFile(
  part: Uint8Array,
  wanted: (path: string) => boolean,
  maxBytes: number,
): Uint8Array | undefined {
  return readBackupFiles(part, wanted, maxBytes)?.[0];
}

/** Where the files of the backup in `part` are, and its log, which names them. */
function open_backup(part: Uint8Array) {
  check(part.length >= HEADER_SIZE);
  const header = UTF16.decode(part.subarray(0, HEADER_SIZE));
  const directory_offset = whole_number(element_text(header, "m_cbOffsetHeader"));
  const directory_size = whole_number(element_text(header, "DataSize"));
  check(directory_offset + directory_size <= part.length);
  const directory = UTF16.decode(
    part.subarray(directory_offset, directory_offset + directory_size),
  );
  const stored = new Map<string, { offset: number; size: number }>();
  for (const [entry] of directory.matchAll(/<BackupFile>.*?<\/BackupFile>/gsu)) {
    const offset = whole_number(element_text(entry, "m_cbOffsetHeader"));
    const size = whole_number(element_text(entry, "Size"));
    check(size >= CRC_SIZE && offset + size <= part.length);
    stored.set(element_text(entry, "Path") ?? "", { offset, size });
  }
  const log = stored.get("LOG");
  check(log !== undefined);
  return {
    stored,
    log: UTF16.decode(part.subarray(log.offset, log.offset + log.size - CRC_SIZE)),
  };
}

/**
 * Whether Sheetwrite wrote the data model in `part`, and Excel hasn't changed it since. Excel
 * 16.0.20625 names a folder of its own in every model that it has loaded, also when nothing in it
 * was changed; a model that it hasn't loaded keeps its bytes.
 */
export function isOwnModel(part: Uint8Array): boolean {
  try {
    return element_text(open_backup(part).log, "ServerRoot") === MODEL_SERVER_ROOT;
  } catch (error) {
    if (error instanceof UnreadableBackup || error instanceof RangeError) return false;
    throw error;
  }
}

/**
 * The contents of every file of the backup in `part` whose path, with `\`
 * separators, `wanted` accepts, in the backup log's order; undefined when
 * the part cannot be read. `maxBytes` bounds their total size.
 */
export function readBackupFiles(
  part: Uint8Array,
  wanted: (path: string) => boolean,
  maxBytes: number,
): Uint8Array[] | undefined {
  try {
    const { stored, log } = open_backup(part);
    const contents: Uint8Array[] = [];
    let total = 0;
    for (const [entry] of log.matchAll(/<BackupFile>.*?<\/BackupFile>/gsu)) {
      const path = unescape_text(element_text(entry, "Path") ?? "");
      if (!wanted(path)) continue;
      const file = stored.get(element_text(entry, "StoragePath") ?? "");
      check(file !== undefined);
      const content = unpack_blocks(part.subarray(file.offset, file.offset + file.size - CRC_SIZE));
      total += content.length;
      check(total <= maxBytes);
      contents.push(content);
    }
    return contents;
  } catch (error) {
    // A part this reader cannot follow is reported by the caller, like a part without the file.
    if (error instanceof UnreadableBackup || error instanceof RangeError) return undefined;
    throw error;
  }
}
