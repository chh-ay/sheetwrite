import type { PowerQueryCodec, SheetwriteAddon } from "@sheetwrite/core";

import { createQueriesAddon, type QueriesAddonOptions, type QueryEngineOptions } from "./addon.js";
import type { QueryEngine } from "./types.js";

export { type QueriesAddonOptions, type QueryEngineOptions, querySessionOf } from "./addon.js";

export { QueryError } from "./errors.js";
export type {
  QueryDefinitionResult,
  QueryFetchContext,
  QueryFetchRequest,
  QueryFetchResult,
  QueryFetchSource,
  QueryOutputBlock,
  QueryRefreshOptions,
  QueryRefreshResult,
  QuerySession,
  QuerySessionOptions,
} from "./session.js";
export type {
  QueryAggregate,
  QueryBatch,
  QueryColumn,
  QueryColumnSpec,
  QueryColumnType,
  QueryDiagnostic,
  QueryEngine,
  QueryInput,
  QueryJoinKind,
  QueryLimits,
  QueryMixedLanes,
  QueryPredicate,
  QuerySource,
  QueryStep,
} from "./types.js";

/**
 * Loads the query engine. Importing this package loads no WASM; this call,
 * `loadPowerQueryCodec` and the queries add-on load it.
 *
 * @example
 * ```ts
 * import { loadQueryEngine } from "@sheetwrite/queries";
 *
 * async function selectLargeTotals() {
 *   const engine = await loadQueryEngine();
 *   const source = engine.parse(
 *     new TextEncoder().encode('[{"Total":120},{"Total":75}]'),
 *     { format: "json", columns: [{ id: "total", name: "Total", type: "number" }] },
 *   );
 *
 *   return engine.execute(source, [
 *     { kind: "filter", predicate: { kind: "compare", column: "total", op: "gte", value: 100 } },
 *   ]);
 * }
 * ```
 *
 * @returns The engine, once its WASM is loaded.
 */
export async function loadQueryEngine(options: QueryEngineOptions = {}): Promise<QueryEngine> {
  // The bridge loads with the WASM, so a page that runs no query never loads it.
  const [wasm, { createEngine: create_engine }] = await Promise.all([
    import("../pkg/sheetwrite_queries.js"),
    import("./bridge.js"),
  ]);
  await wasm.default(options.wasm === undefined ? undefined : { module_or_path: options.wasm });

  return create_engine(wasm);
}

/**
 * The queries add-on. Each grid with a `fetchSource`, from `options` or from
 * `createGrid(host, { addons: { queries: { ... } } })`, gets a query session:
 * its Get Data, Refresh All and Queries & Connections commands, bound to the
 * `fetchSource` you pass. The engine and its WASM load in the background when
 * such a grid is created; pages without the add-on load no query code. Get
 * the session with `querySessionOf(grid)`.
 *
 * @example
 * ```ts
 * import { createGrid, type Workbook } from "@sheetwrite/core";
 * import { queriesAddon } from "@sheetwrite/queries";
 *
 * function showWorkbook(host: HTMLElement, workbook: Workbook) {
 *   const queries = queriesAddon({
 *     fetchSource: async (request, { signal }) => {
 *       const response = await fetch(`/sources/${request.sourceId}`, { signal });
 *       return { kind: "bytes", bytes: new Uint8Array(await response.arrayBuffer()) };
 *     },
 *   });
 *   return createGrid(host, { workbook, engine: { addons: [queries] } });
 * }
 * ```
 *
 * @returns The add-on, for `engine.addons` of `createGrid` or `addons` of `initSheetwrite`.
 */
export function queriesAddon(
  options: QueriesAddonOptions = {},
): SheetwriteAddon<QueriesAddonOptions> {
  return createQueriesAddon(loadQueryEngine, options);
}

/**
 * Loads the Power Query codec for XLSX import and export. It translates saved
 * queries to M and reads imported M as text; it never evaluates M.
 *
 * @example
 * ```ts
 * import type { WorkbookSnapshot } from "@sheetwrite/core";
 * import { loadPowerQueryCodec } from "@sheetwrite/queries";
 *
 * async function exportedM(snapshot: WorkbookSnapshot) {
 *   const codec = await loadPowerQueryCodec();
 *   return codec.encode(snapshot.workbook.queries ?? []).section;
 * }
 * ```
 *
 * @returns The codec, once the queries WASM is loaded.
 */
export async function loadPowerQueryCodec(
  options: QueryEngineOptions = {},
): Promise<PowerQueryCodec> {
  const [wasm, { createPowerQueryCodec: create_power_query_codec }] = await Promise.all([
    import("../pkg/sheetwrite_queries.js"),
    import("./power-query.js"),
  ]);
  await wasm.default(options.wasm === undefined ? undefined : { module_or_path: options.wasm });

  return create_power_query_codec(wasm);
}
