import type { XlsxSourcePart } from "@sheetwrite/core";
import { inflateSync } from "fflate";

/** The bytes of kept part `part`, inflated. */
export function sourcePartBytes(part: XlsxSourcePart): Uint8Array {
  const compressed = Uint8Array.from(atob(part.data), (character) => character.charCodeAt(0));
  return part.method === 0
    ? compressed
    : inflateSync(compressed, { out: new Uint8Array(part.uncompressedSize) });
}
