// Reads the rows of stored tables, the tables only Excel's data model holds,
// from the kept model part each time a store loads such a workbook. The read
// runs in a worker; where a worker cannot start, it runs here one column per
// task.

import type {
  DecodedStoredTable,
  StoredTable,
  XlsxModelStoreReader,
  XlsxSourcePart,
} from "@sheetwrite/core";
import { DEFAULT_XLSX_RESOURCE_LIMITS } from "@sheetwrite/core/codec";

import { decodeStoredTableSteps } from "./stored-table-read.js";
import type { StoredTableReply, StoredTableRequest } from "./stored-table-worker.js";

/** The largest model part the read unpacks, as an import allows. */
const MAX_BYTES = DEFAULT_XLSX_RESOURCE_LIMITS.maxEntryUncompressedBytes;
/** `XlsxSourcePart.method` of a part stored without compression. */
const STORED_METHOD = 0;

/**
 * The bytes of kept part `part`, inflated by the runtime's own
 * decompression, which yields between chunks. This module leaves fflate to
 * the worker and the XLSX codec: a bundler then keeps fflate where core's
 * first load already has it.
 */
async function part_bytes(part: XlsxSourcePart): Promise<Uint8Array> {
  const compressed = Uint8Array.from(atob(part.data), (character) => character.charCodeAt(0));
  if (part.method === STORED_METHOD) return compressed;
  const inflate = new DecompressionStream("deflate-raw");
  const writer = inflate.writable.getWriter();
  void writer.write(compressed);
  void writer.close();
  const bytes = new Uint8Array(part.uncompressedSize);
  let offset = 0;
  for await (const chunk of inflate.readable) {
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  return bytes;
}

/** Reads on the main thread, yielding to other tasks after each column. */
async function on_main_thread(
  part: XlsxSourcePart,
  tables: readonly StoredTable[],
  signal: AbortSignal | undefined,
): Promise<DecodedStoredTable[]> {
  const steps = decodeStoredTableSteps(await part_bytes(part), tables, MAX_BYTES);
  for (;;) {
    signal?.throwIfAborted();
    const step = steps.next();
    if (step.done === true) return step.value;
    const { promise, resolve } = Promise.withResolvers<void>();
    setTimeout(resolve, 0);
    await promise;
  }
}

/** Starts the worker; undefined where it cannot start. */
function start_worker(): Worker | undefined {
  if (typeof Worker === "undefined") return undefined;
  try {
    // One `new Worker(new URL(..., import.meta.url))` expression, the shape
    // bundlers recognize to bundle the worker with its imports.
    return new Worker(new URL("./stored-table-worker.js", import.meta.url), { type: "module" });
  } catch {
    return undefined;
  }
}

/** Sheetwrite's reader of stored tables' rows. */
export const sheetwriteModelStoreReader: XlsxModelStoreReader = {
  decodeStoredTables(part, tables, signal) {
    signal?.throwIfAborted();
    const worker = start_worker();
    if (worker === undefined) return on_main_thread(part, tables, signal);
    const { promise, resolve, reject } = Promise.withResolvers<DecodedStoredTable[]>();
    const finish = () => {
      worker.terminate();
      signal?.removeEventListener("abort", abort);
    };
    const abort = () => {
      finish();
      reject(signal?.reason);
    };
    signal?.addEventListener("abort", abort, { once: true });
    worker.addEventListener("message", (event: MessageEvent<StoredTableReply>) => {
      finish();
      const reply = event.data;
      if ("decoded" in reply) resolve(reply.decoded);
      else reject(new Error(reply.error));
    });
    // The worker script did not load or run (a bundler that did not ship it,
    // a page policy): read here instead.
    const fall_back = () => {
      finish();
      on_main_thread(part, tables, signal).then(resolve, reject);
    };
    worker.addEventListener("error", fall_back);
    worker.addEventListener("messageerror", fall_back);
    const request: StoredTableRequest = { part, tables, maxBytes: MAX_BYTES };
    worker.postMessage(request);
    return promise;
  },
};
