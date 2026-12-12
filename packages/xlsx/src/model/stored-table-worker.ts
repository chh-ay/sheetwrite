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

addEventListener("message", (event: MessageEvent<StoredTableRequest>) => {
  const { part, tables, maxBytes: max_bytes } = event.data;
  let reply: StoredTableReply;
  try {
    reply = { decoded: decodeStoredTables(sourcePartBytes(part), tables, max_bytes) };
  } catch (error) {
    reply = { error: error instanceof Error ? error.message : String(error) };
  }
  postMessage(reply, { transfer: "decoded" in reply ? buffers(reply.decoded) : [] });
});
