import type { XlsxSourcePart } from "@sheetwrite/core";
import { inflateSync } from "fflate";

/** The bytes of kept part `part`, inflated. */
export function sourcePartBytes(part: XlsxSourcePart): Uint8Array {
  // A loop, not `Uint8Array.from` with a callback per byte: a model part is tens of megabytes.
  const binary = atob(part.data);
  const compressed = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1)
    compressed[index] = binary.charCodeAt(index);
  return part.method === 0
    ? compressed
    : inflateSync(compressed, { out: new Uint8Array(part.uncompressedSize) });
}
