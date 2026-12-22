/**
 * The row order of a `permuteRows` operation: base64 of one little-endian
 * `u32` per row of the range, so that the operation stays JSON-safe. Text is
 * the sync and history format only; the engine checks, inverts and applies
 * the decoded values.
 */
import { type AxisChange, indexAfterChange } from "./axis-resize.js";
import { piecesAfterChange, wholeRange } from "./range-pieces.js";
import type { DocumentOp } from "./types/document.js";

/** An operation that moves the rows of a range by a permutation. */
export type PermuteRowsOperation = Extract<DocumentOp, { op: "permuteRows" }>;

/** The only encoding of a row order. */
export const ROW_ORDER_ENCODING = "u32le-base64-v1";

const BYTES_PER_ROW = 4;

// Typed arrays use the platform byte order, which is little-endian on every
// platform that runs WebAssembly, so the bytes of a `Uint32Array` are the wire bytes.

/** Base64 text of a row order. */
export function encodeRowOrder(order: Uint32Array): string {
  return new Uint8Array(order.buffer, order.byteOffset, order.byteLength).toBase64();
}

/**
 * The row order of an operation, or `null` when its text is not base64 of one
 * value per row of the range. The engine checks that it is a permutation.
 */
export function decodeRowOrder(operation: PermuteRowsOperation): Uint32Array | null {
  const rows = Math.abs(operation.range.end.row - operation.range.start.row) + 1;
  let bytes: Uint8Array;
  try {
    bytes = Uint8Array.fromBase64(operation.order);
  } catch (error) {
    // The decoder's answer to text that is not base64.
    if (error instanceof SyntaxError) return null;
    throw error;
  }
  if (operation.encoding !== ROW_ORDER_ENCODING || bytes.length !== rows * BYTES_PER_ROW) {
    return null;
  }

  return new Uint32Array(bytes.buffer);
}

/**
 * A sort as it applies after `change`, which someone else made to the sorted sheet. Rows that
 * weren't sorted and now lie between the others keep their place; columns that came between them
 * are left out. Null when the edit deleted a sorted row.
 */
export function rowOrderAfter(
  operation: PermuteRowsOperation,
  change: AxisChange,
): PermuteRowsOperation[] | null {
  const { range } = operation;
  if (range.sheet !== change.sheet) return [operation];

  const pieces = piecesAfterChange(wholeRange(range), change);
  if (change.axis === "col") return pieces.map((piece) => ({ ...operation, range: piece.range }));

  const place = indexAfterChange(change);
  const order = decodeRowOrder(operation);
  const moved = order && Array.from(order, (_, offset) => place(range.start.row + offset));
  if (!moved || moved.includes(null)) return null;

  const rows = pieces.map((piece) => piece.range);
  const first = Math.min(...rows.map(({ start }) => start.row));
  const last = Math.max(...rows.map(({ end }) => end.row));
  const next = Uint32Array.from({ length: last - first + 1 }, (_, offset) => offset);
  for (const [target, source] of order.entries()) {
    next[moved[target]! - first] = moved[source]! - first;
  }

  const sorted = {
    ...range,
    start: { ...range.start, row: first },
    end: { ...range.end, row: last },
  };
  return [{ ...operation, range: sorted, order: encodeRowOrder(next) }];
}
