import { inflateSync } from "fflate";

import { errorMessage } from "./error-text.js";
import { SheetwriteError, type SheetwriteErrorMessage } from "./errors.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp, PackedCellBlock } from "./types/document.js";

export const MAX_RESTORE_BLOCK_DECODED_BYTES = 64 * 1024 * 1024;
const MAX_RESTORE_BLOCK_CELLS = 4_000_000;
type RestoreBlock = Extract<DocumentOp, { op: "restoreBlock" }>;

/** A restore block that does not encode a valid cell block. */
export function invalidRestoreBlock(cause?: unknown): never {
  throw new SheetwriteError(
    "invalid-operations",
    "transaction",
    errorMessage("restore-block-invalid", "Invalid restore block"),
    cause === undefined ? {} : { cause },
  );
}

/** A restore block above its cell or decoded byte limit. */
export function restoreBlockLimit(message: SheetwriteErrorMessage): SheetwriteError {
  return new SheetwriteError("resource-limit", "transaction", message);
}

/** Check that `block` stays within `MAX_RESTORE_BLOCK_CELLS`. */
export function assertRestoreBlockCells(block: PackedCellBlock): void {
  if (block.rowCount > Math.floor(MAX_RESTORE_BLOCK_CELLS / block.colCount)) {
    throw restoreBlockLimit(
      errorMessage("restore-block-cell-limit", "Restore block exceeds the cell limit"),
    );
  }
}

/**
 * Check that `block` stays within the cell limit and has exactly the rows and
 * columns of `range`, with a style table for any style IDs.
 */
export function assertRestoreBlockFits(range: Range, block: PackedCellBlock): void {
  assertRestoreBlockCells(block);
  if (
    block.rowCount !== Math.abs(range.end.row - range.start.row) + 1 ||
    block.colCount !== Math.abs(range.end.col - range.start.col) + 1 ||
    (block.styleIds !== undefined && block.styleTable === undefined)
  )
    invalidRestoreBlock();
}

/** Decode bounded JSON; callers must validate the packed cell fields before use. */
export function decodeRestoreBlockPayload(operation: RestoreBlock): PackedCellBlock {
  if (
    operation.encoding !== "deflate-json-v1" ||
    !Number.isSafeInteger(operation.decodedBytes) ||
    operation.decodedBytes <= 0 ||
    operation.decodedBytes > MAX_RESTORE_BLOCK_DECODED_BYTES ||
    typeof operation.data !== "string" ||
    operation.data.length === 0 ||
    operation.data.length > 4 * Math.ceil((MAX_RESTORE_BLOCK_DECODED_BYTES + 65536) / 3) ||
    operation.data.length % 4 !== 0 ||
    !/^[A-Za-z0-9+/]*={0,2}$/.test(operation.data)
  )
    invalidRestoreBlock();
  const compressed = decode_canonical_base64(operation.data);
  // fflate's fixed output buffer does not report truncation. Independently walk
  // the stream first, checking its exact expansion without allocating output.
  inspect_deflate(compressed, operation.decodedBytes);
  const bytes = inflateSync(compressed, { out: new Uint8Array(operation.decodedBytes) });
  if (bytes.length !== operation.decodedBytes) invalidRestoreBlock();
  const block = JSON.parse(
    new TextDecoder("utf-8", { fatal: true }).decode(bytes),
  ) as PackedCellBlock;
  if (!block || typeof block !== "object") invalidRestoreBlock();
  assertRestoreBlockFits(operation.range, block);
  return block;
}

/** `Uint8Array.fromBase64` (ES2026); the ES2024 library this package compiles against lacks it. */
type NativeBase64Decoder = (
  data: string,
  options: { readonly lastChunkHandling: "strict" },
) => Uint8Array;

/**
 * Bytes of `data`, which the caller has checked for the base64 alphabet,
 * padding position and length. Only the canonical spelling of those bytes is
 * accepted, so one compressed stream has exactly one wire form.
 */
function decode_canonical_base64(data: string): Uint8Array {
  // Native since Chromium 140, Firefox 133 and Safari 18.2; "strict" rejects
  // nonzero padding bits, which is what makes an encoding non-canonical.
  const from_base64: NativeBase64Decoder | undefined = Reflect.get(Uint8Array, "fromBase64");
  if (typeof from_base64 === "function") {
    try {
      return from_base64.call(Uint8Array, data, { lastChunkHandling: "strict" });
    } catch (error) {
      invalidRestoreBlock(error);
    }
  }
  const binary = atob(data);
  if (btoa(binary) !== data) invalidRestoreBlock();
  return Uint8Array.from(binary, (char) => char.charCodeAt(0));
}

type Huffman = { codes: Map<number, number>[]; max: number };
function huffman(lengths: readonly number[], allow_single_or_empty = false): Huffman {
  const counts = new Array<number>(16).fill(0);
  for (const length of lengths) {
    if (length < 0 || length > 15) invalidRestoreBlock();
    if (length) counts[length] = (counts[length] ?? 0) + 1;
  }
  const next = new Array<number>(16).fill(0);
  let left = 1;
  for (let length = 1; length <= 15; length++) {
    left = left * 2 - (counts[length] ?? 0);
    if (left < 0) invalidRestoreBlock();
    next[length] = ((next[length - 1] ?? 0) + (counts[length - 1] ?? 0)) * 2;
  }
  const codes = Array.from({ length: 16 }, () => new Map<number, number>());
  let max = 0;
  lengths.forEach((length, symbol) => {
    if (!length) return;
    max = Math.max(max, length);
    const level = codes[length];
    const code = next[length];
    if (!level || code === undefined) invalidRestoreBlock();
    level.set(code, symbol);
    next[length] = code + 1;
  });
  if (left !== 0 && !(allow_single_or_empty && max <= 1)) invalidRestoreBlock();
  return { codes, max };
}

const LENGTH_BASE = [
  3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
  163, 195, 227, 258,
];
const LENGTH_BITS = [
  0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE = [
  1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049,
  3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_BITS = [
  0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];
const CODE_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
const FIXED_LITERAL = huffman(
  Array.from({ length: 288 }, (_, i) => (i < 144 ? 8 : i < 256 ? 9 : i < 280 ? 7 : 8)),
);
const FIXED_DISTANCE = huffman(new Array<number>(32).fill(5));

// RFC 1951 Huffman symbols are read most-significant-bit first, whereas other
// fields are little-endian. Tracking output length validates back-reference
// distances without retaining decompressed bytes.
function inspect_deflate(data: Uint8Array, expected: number): void {
  let bit = 0;
  let output = 0;
  const bits = (count: number): number => {
    if (bit + count > data.length * 8) invalidRestoreBlock();
    let value = 0;
    for (let i = 0; i < count; i++, bit++)
      value |= (((data[bit >>> 3] ?? 0) >>> (bit & 7)) & 1) << i;
    return value;
  };

  const symbol = (tree: Huffman): number => {
    let code = 0;
    for (let length = 1; length <= tree.max; length++) {
      code = code * 2 + bits(1);
      const result = tree.codes[length]?.get(code);
      if (result !== undefined) return result;
    }

    return invalidRestoreBlock();
  };

  const add = (count: number): void => {
    output += count;
    if (output > expected || output > MAX_RESTORE_BLOCK_DECODED_BYTES) invalidRestoreBlock();
  };

  let final = false;
  do {
    final = bits(1) === 1;
    const kind = bits(2);
    if (kind === 0) {
      bit = Math.ceil(bit / 8) * 8;
      const length = bits(16);
      if ((length ^ bits(16)) !== 65535) invalidRestoreBlock();
      add(length);
      if (bit + length * 8 > data.length * 8) invalidRestoreBlock();
      bit += length * 8;
      continue;
    }

    if (kind === 3) invalidRestoreBlock();
    let literal = FIXED_LITERAL;
    let distance = FIXED_DISTANCE;
    if (kind === 2) {
      const literals = bits(5) + 257;
      const distances = bits(5) + 1;
      if (literals > 286) invalidRestoreBlock();
      const count = bits(4) + 4;
      const lengths = new Array<number>(19).fill(0);
      for (let i = 0; i < count; i++) {
        const index = CODE_ORDER[i];
        if (index === undefined) invalidRestoreBlock();
        lengths[index] = bits(3);
      }

      const tree = huffman(lengths);
      const all: number[] = [];
      while (all.length < literals + distances) {
        const value = symbol(tree);
        if (value < 16) all.push(value);
        else {
          if (value === 16 && all.length === 0) invalidRestoreBlock();
          const repeat = value === 16 ? bits(2) + 3 : value === 17 ? bits(3) + 3 : bits(7) + 11;
          const length = value === 16 ? (all[all.length - 1] ?? invalidRestoreBlock()) : 0;
          if (all.length + repeat > literals + distances) invalidRestoreBlock();
          for (let i = 0; i < repeat; i++) all.push(length);
        }
      }

      if (all[256] === 0) invalidRestoreBlock();
      literal = huffman(all.slice(0, literals), true);
      distance = huffman(all.slice(literals), true);
    }

    for (;;) {
      const value = symbol(literal);
      if (value < 256) add(1);
      else if (value === 256) break;
      else {
        if (value > 285) invalidRestoreBlock();
        const index = value - 257;
        const length =
          (LENGTH_BASE[index] ?? invalidRestoreBlock()) +
          bits(LENGTH_BITS[index] ?? invalidRestoreBlock());
        const dist = symbol(distance);
        if (dist > 29) invalidRestoreBlock();
        if (
          (DISTANCE_BASE[dist] ?? invalidRestoreBlock()) +
            bits(DISTANCE_BITS[dist] ?? invalidRestoreBlock()) >
          output
        )
          invalidRestoreBlock();
        add(length);
      }
    }
  } while (!final);

  if (Math.ceil(bit / 8) !== data.length || output !== expected) invalidRestoreBlock();
}
