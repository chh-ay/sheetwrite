import { deflateSync } from "fflate";

import { bytesToBase64 } from "./base64.js";
import { validateDocumentOperationShape } from "./document-protocol.js";
import { errorMessage } from "./error-text.js";
import { boundedJsonByteLength, JsonByteLengthError } from "./json-bytes.js";
import {
  assertRestoreBlockCells,
  assertRestoreBlockFits,
  invalidRestoreBlock,
  MAX_RESTORE_BLOCK_DECODED_BYTES,
  restoreBlockLimit,
} from "./restore-block-codec.js";
import { preparedRestore } from "./transaction-preparation.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp, PackedCellBlock } from "./types/document.js";

export { MAX_RESTORE_BLOCK_DECODED_BYTES };

type RestoreBlock = Extract<DocumentOp, { op: "restoreBlock" }>;

function assert_block(range: Range, block: PackedCellBlock): void {
  assertRestoreBlockFits(range, block);
  if (validateDocumentOperationShape({ op: "setBlock", range, block }).length)
    invalidRestoreBlock();
}

export function encodeRestoreBlock(range: Range, block: PackedCellBlock): RestoreBlock {
  assert_block(range, block);
  // Inspect before stringify so a rejected block cannot allocate an oversized JSON string.
  try {
    boundedJsonByteLength(block, MAX_RESTORE_BLOCK_DECODED_BYTES, {
      omitUndefinedProperties: true,
    });
  } catch (error) {
    if (error instanceof JsonByteLengthError && error.code === "payload-limit") {
      throw restoreBlockLimit(
        errorMessage("restore-block-byte-limit", "Restore block exceeds the decoded byte limit"),
      );
    }
    invalidRestoreBlock(error);
  }
  return encodeMeasuredRestoreBlock(range, block, undefined);
}

/**
 * Encode a block from the engine's snapshot builder. The builder made the
 * block from plain scalar arrays and measured it, so the JSON-safety walk of
 * `encodeRestoreBlock` is skipped. A `decodedBytes` above the limit rejects
 * the block before it is stringified.
 */
export function encodeMeasuredRestoreBlock(
  range: Range,
  block: PackedCellBlock,
  decodedBytes: number | undefined,
): RestoreBlock {
  assertRestoreBlockCells(block);
  if (decodedBytes !== undefined && decodedBytes > MAX_RESTORE_BLOCK_DECODED_BYTES) {
    throw restoreBlockLimit(
      errorMessage("restore-block-byte-limit", "Restore block exceeds the decoded byte limit"),
    );
  }
  const bytes = new TextEncoder().encode(JSON.stringify(block));
  if (bytes.length > MAX_RESTORE_BLOCK_DECODED_BYTES) {
    throw restoreBlockLimit(
      errorMessage("restore-block-byte-limit", "Restore block exceeds the decoded byte limit"),
    );
  }
  // The fastest level: undo data is mostly numbers and text that higher levels
  // shrink by under 5 percent at two to three times the cost.
  const compressed = deflateSync(bytes, { level: 1 });
  return {
    op: "restoreBlock",
    range: { ...range, start: { ...range.start }, end: { ...range.end } },
    encoding: "deflate-json-v1",
    decodedBytes: bytes.length,
    data: bytesToBase64(compressed),
  };
}

/** Cells compressed to estimate how well a whole block compresses. */
const ESTIMATE_SAMPLE_CELLS = 65_536;
/** Base64 writes 4 characters for every 3 bytes. */
const BASE64_EXPANSION = 4 / 3;

/**
 * Estimate the encoded bytes of `encodeRestoreBlock(range, block)` from its
 * leading rows, without encoding the whole block. Compression of a large block
 * costs about as much as applying it, so callers skip the attempt when the
 * estimate cannot fit their byte limit.
 */
export function estimateRestoreBlockBytes(block: PackedCellBlock): number {
  const sample_rows = Math.max(
    1,
    Math.min(block.rowCount, Math.floor(ESTIMATE_SAMPLE_CELLS / Math.max(1, block.colCount))),
  );
  const sample_cells = sample_rows * block.colCount;
  const sample = new TextEncoder().encode(
    JSON.stringify({
      rowCount: sample_rows,
      colCount: block.colCount,
      values: block.values.slice(0, sample_cells),
      styleTable: block.styleTable,
      styleIds: block.styleIds?.slice(0, sample_cells),
    }),
  );
  const compressed = deflateSync(sample, { level: 1 }).length;
  return Math.ceil(((compressed * block.rowCount) / sample_rows) * BASE64_EXPANSION);
}

export function restoreBlockFacts(operation: RestoreBlock) {
  const prepared = preparedRestore(operation, validateDocumentOperationShape);
  if (prepared.errors.length > 0) invalidRestoreBlock();
  const block = prepared.block;
  if (
    block.rowCount !== Math.abs(operation.range.end.row - operation.range.start.row) + 1 ||
    block.colCount !== Math.abs(operation.range.end.col - operation.range.start.col) + 1 ||
    (block.styleIds !== undefined && block.styleTable === undefined)
  )
    invalidRestoreBlock();
  return prepared;
}

/** Return a decoded block for codec consumers and privately owned rebase transforms. */
export function decodeRestoreBlock(operation: RestoreBlock): PackedCellBlock {
  return restoreBlockFacts(operation).block;
}
