import type { XlsxSourcePart } from "@sheetwrite/core";
import { base64ToBytes } from "@sheetwrite/core/codec";
import { inflateSync } from "fflate";

/** The bytes of kept part `part`, inflated. */
export function sourcePartBytes(part: XlsxSourcePart): Uint8Array {
  const compressed = base64ToBytes(part.data);
  return part.method === 0
    ? compressed
    : inflateSync(compressed, { out: new Uint8Array(part.uncompressedSize) });
}
