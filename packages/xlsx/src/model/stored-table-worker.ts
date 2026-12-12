// The worker that reads the rows of stored tables from a kept model part, so
// unpacking and decoding a large model stays off the main thread. The typed
// arrays it reads go back in the transfer list, without a copy.

import type { DecodedStoredTable, StoredTable, XlsxSourcePart } from "@sheetwrite/core";

import { sourcePartBytes } from "../source-part.js";
import { decodeStoredTables } from "./stored-table-read.js";

/** What the main thread asks the worker to read. */
export interface StoredTableRequest {
  readonly part: XlsxSourcePart;
  readonly tables: readonly StoredTable[];
  readonly maxBytes: number;
}

/** The worker's answer: the rows, or why they could not be read. */
export type StoredTableReply =
  | { readonly decoded: DecodedStoredTable[] }
  | { readonly error: string };

/** The buffers behind `decoded`'s typed arrays, each once. */
function buffers(decoded: readonly DecodedStoredTable[]): ArrayBuffer[] {
  const found = new Set<ArrayBufferLike>();
  for (const table of decoded) {
    for (const column of table.columns) {
      found.add(column.ids.buffer);
      const values = column.values;
      if (values.encoding === "text") found.add(values.ends.buffer);
      else if (values.encoding === "numbers") found.add(values.numbers.buffer);
    }
  }
  return [...found].filter((buffer): buffer is ArrayBuffer => buffer instanceof ArrayBuffer);
}

/** The worker's answer to `request`, and the buffers it transfers. */
export function answerStoredTableRequest(request: StoredTableRequest): {
  reply: StoredTableReply;
  transfer: ArrayBuffer[];
} {
  const { part, tables, maxBytes: max_bytes } = request;
  try {
    const decoded = decodeStoredTables(sourcePartBytes(part), tables, max_bytes);
    return { reply: { decoded }, transfer: buffers(decoded) };
  } catch (error) {
    return {
      reply: { error: error instanceof Error ? error.message : String(error) },
      transfer: [],
    };
  }
}

addEventListener("message", (event: MessageEvent<StoredTableRequest>) => {
  const { reply, transfer } = answerStoredTableRequest(event.data);
  postMessage(reply, { transfer });
});
