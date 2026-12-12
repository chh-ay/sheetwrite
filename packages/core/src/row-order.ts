/**
 * The row order of a `permuteRows` operation: base64 of one little-endian
 * `u32` per row of the range, so that the operation stays JSON-safe. Text is
 * the sync and history format only; the engine checks, inverts and applies
 * the decoded values.
 */
import { base64ToBytes, bytesToBase64 } from "./base64.js";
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
  return bytesToBase64(new Uint8Array(order.buffer, order.byteOffset, order.byteLength));
}

/**
 * The row order of an operation, or `null` when its text is not base64 of one
 * value per row of the range. The engine checks that it is a permutation.
 */
export function decodeRowOrder(operation: PermuteRowsOperation): Uint32Array | null {
  const rows = Math.abs(operation.range.end.row - operation.range.start.row) + 1;
  let bytes: Uint8Array;
  try {
    bytes = base64ToBytes(operation.order);
  } catch (error) {
    // The runtime's decoder throws a SyntaxError and `atob` a DOMException.
    if (error instanceof SyntaxError || error instanceof DOMException) return null;
    throw error;
  }
  if (operation.encoding !== ROW_ORDER_ENCODING || bytes.length !== rows * BYTES_PER_ROW) {
    return null;
  }

  return new Uint32Array(bytes.buffer);
}
