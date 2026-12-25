import type {
  PowerQueryCodec,
  PowerQueryExport,
  PowerQueryImport,
  PowerQueryLoss,
  PowerQueryUnsupported,
  SavedQuery,
} from "@sheetwrite/core";

import type * as WasmBindings from "../pkg/sheetwrite_queries.js";
import { savedQueryJson, savedQueryOf } from "./definitions.slop.js";
import { QueryError } from "./errors.js";

type WasmModule = typeof WasmBindings;

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function failure<T>(wasm: WasmModule, operation: () => T): T {
  try {
    return operation();
  } catch (cause) {
    if (cause instanceof wasm.QueryFailure) {
      try {
        throw new QueryError({ code: cause.takeCode(), column: null, step: null, row: null });
      } finally {
        cause.free();
      }
    }

    throw cause;
  }
}

function named_losses(
  found: readonly WasmBindings.QueryLoss[],
  queries: readonly SavedQuery[],
): PowerQueryLoss[] {
  return found.flatMap((loss) => {
    const { query: index, step, code } = loss;
    loss.free();
    const query = queries[index];
    return query === undefined ? [] : [{ query: query.id, step: step ?? null, code }];
  });
}

function encode(wasm: WasmModule, queries: readonly SavedQuery[]): PowerQueryExport {
  const section = failure(wasm, () => wasm.emitPowerQuery(queries.map(savedQueryJson)));

  try {
    return {
      section: section.takeText(),
      members: section.takeMembers(),
      losses: named_losses(section.takeLosses(), queries),
    };
  } finally {
    section.free();
  }
}

function decode(wasm: WasmModule, section: string): PowerQueryImport {
  const imported = failure(wasm, () => wasm.importPowerQuery(section));

  try {
    const queries = imported.takeQueries().map(savedQueryOf);
    const losses = named_losses(imported.takeLosses(), queries);

    // Places are counted in bytes of UTF-8, so the member text is cut from the encoded document.
    const bytes = encoder.encode(section);
    const unsupported = imported.takeUnsupported().map((entry): PowerQueryUnsupported => {
      const { member, reason, detail, start, end } = entry;
      entry.free();
      return { member, reason, detail, text: decoder.decode(bytes.subarray(start, end)) };
    });

    return { queries, losses, unsupported };
  } finally {
    imported.free();
  }
}

/** Binds the codec to a loaded query engine artifact. */
export function createPowerQueryCodec(wasm: WasmModule): PowerQueryCodec {
  return {
    encode: (queries) => encode(wasm, queries),
    decode: (section) => decode(wasm, section),
  };
}
