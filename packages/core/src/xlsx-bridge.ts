import { resolveChartView } from "./charts-live.js";
import { isDashboard } from "./dashboard.js";
import {
  type EngineFamily,
  isEngineFamilyLoaded,
  loadEngineFamilies,
  requestedFamiliesLoaded,
} from "./engine.js";
import { errorMessage } from "./error-text.js";
import { normalizeSheetwriteError, SheetwriteError } from "./errors.js";
import { readableBytes } from "./export-stream.js";
import { MODEL_SAVE_FAMILIES, slopModelTableIds } from "./new-excel-model.js";
import { withSheetViews } from "./saved-sheet-views.js";
import {
  admitOpenedSnapshot,
  discardOpenedSnapshot,
  markStoreBuiltSnapshot,
} from "./snapshot-check.js";
import { SheetwriteStore } from "./store.js";
import { autoFilterBody, filterScopes } from "./store/autofilter.js";
import { requireAllCells, type StoreDataEngine } from "./store/data-engine.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellScalar } from "./types/cell.js";
import type { ChartView } from "./types/chart.js";
import type { SheetId } from "./types/coordinates.js";
import type { ColumnarData } from "./types/data.js";
import type { Sheet, SheetSnapshot, Workbook, WorkbookSnapshot } from "./types/document.js";
import type { Grid } from "./types/grid.js";
import type { Store } from "./types/store.js";
import type {
  XlsxFormulaValueExport,
  XlsxSpillExport,
  XlsxWorkbookBackend,
  XlsxWorkbookExportContext,
  XlsxWorkbookOptions,
} from "./types/xlsx.js";
import { tableHasDataRow } from "./workbook-table.js";
import {
  xlsxTableExportBackend,
  xlsxTableImportBackend,
  xlsxWorkbookBackend,
} from "./xlsx-slots.js";
import { hasAdmittedXlsxSource } from "./xlsx-source.js";
import { XlsxStoreCells } from "./xlsx-store-cells.js";

function missing_xlsx_backend(
  function_name: string,
  operation: "xlsx-import" | "xlsx-export",
): SheetwriteError {
  return new SheetwriteError(
    "optional-backend-unavailable",
    operation,
    errorMessage(
      "xlsx-addon-not-installed",
      `Sheetwrite: XLSX add-on not installed. Install @sheetwrite/xlsx and call initSheetwrite({ addons: [xlsxAddon()] }) before calling ${function_name}.`,
    ),
    { context: { backend: "xlsx", functionName: function_name }, retryable: false },
  );
}

/**
 * Characters of a registered backend name copied into a failure context. A name
 * is an identifier, but it comes from the host, so a long one is cut.
 */
const MAX_BACKEND_NAME_LENGTH = 256;

/** Which public XLSX call failed, through which registered backend. */
interface XlsxCallSite {
  readonly operation: "xlsx-import" | "xlsx-export";
  readonly backend: string;
  readonly functionName: string;
}

/**
 * The rejection of a failed XLSX call. An abort is not a failure: once the
 * caller's signal fired, the result is `signal.reason`, unwrapped.
 */
function xlsx_call_failure(
  error: unknown,
  signal: AbortSignal | undefined,
  site: XlsxCallSite,
): unknown {
  if (signal?.aborted) return signal.reason;
  return normalizeSheetwriteError(
    error,
    site.operation === "xlsx-export" ? "export-failed" : "xlsx-import-failed",
    site.operation,
    {
      backend: site.backend.slice(0, MAX_BACKEND_NAME_LENGTH),
      functionName: site.functionName,
    },
  );
}

/** The table export writes the active sheet, or the first one. */
function require_table_cells(workbook: Workbook, store: Store): void {
  const { activeSheet: active, sheets } = workbook;
  const sheet = sheets.find(({ id }) => id === active) ?? sheets[0];
  if (sheet !== undefined) requireAllCells(store, sheet.id);
}

/**
 * Exports a table model through the registered optional XLSX backend.
 *
 * @example
 * ```ts
 * import { xlsxAddon } from "@sheetwrite/xlsx";
 * import { initSheetwrite, toXlsxTable, downloadBytes, type Workbook, type Store } from "@sheetwrite/core";
 *
 * await initSheetwrite({ addons: [xlsxAddon()] });
 * async function download(workbook: Workbook, store: Store) {
 *   const bytes = await toXlsxTable(workbook, store);
 *   downloadBytes(bytes, "table.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
 * }
 * ```
 * @returns The bytes of the `.xlsx` file.
 * @see fromXlsxTable
 */
export async function toXlsxTable(
  workbook: Workbook,
  store: Store,
  options?: XlsxWorkbookOptions,
): Promise<Uint8Array> {
  const backend = xlsxTableExportBackend();
  if (!backend) throw missing_xlsx_backend("toXlsxTable", "xlsx-export");
  try {
    options?.signal?.throwIfAborted();
    require_table_cells(workbook, store);
    return await backend.toXlsxTable(workbook, store, options);
  } catch (error) {
    throw xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-export",
      backend: backend.name,
      functionName: "toXlsxTable",
    });
  }
}

/**
 * Stream table XLSX bytes without holding the finished file in memory.
 *
 * @returns The `.xlsx` file's bytes, produced as the stream is read; cancelling
 *   the stream stops the export.
 */
export function toXlsxTableStream(
  workbook: Workbook,
  store: Store,
  options?: XlsxWorkbookOptions,
): ReadableStream<Uint8Array> {
  const backend = xlsxTableExportBackend();
  const write = backend?.toXlsxTableStream?.bind(backend);
  if (!backend || !write) throw missing_xlsx_backend("toXlsxTableStream", "xlsx-export");
  const bytes = async function* (): AsyncGenerator<Uint8Array> {
    require_table_cells(workbook, store);
    yield* write(workbook, store, options);
  };
  return readableBytes(bytes(), (error) =>
    xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-export",
      backend: backend.name,
      functionName: "toXlsxTableStream",
    }),
  );
}

/**
 * Parse the first sheet of `.xlsx` bytes into `ColumnarData`. The first parsed
 * row is treated as the header and its cell text becomes each column's key.
 * Numbers stay numbers, date cells use the date-serial convention, strings are
 * verbatim, and empty cells become `null`.
 *
 * @example
 * ```ts
 * import { xlsxAddon } from "@sheetwrite/xlsx";
 * import { fromXlsxTable, initSheetwrite } from "@sheetwrite/core";
 *
 * await initSheetwrite({ addons: [xlsxAddon()] });
 * async function openTable(file: File) {
 *   return fromXlsxTable(await file.arrayBuffer());
 * }
 * ```
 * @param data - The bytes of an `.xlsx` file.
 * @param options - A signal that stops the import, resource limits, and a warning callback.
 * @returns The first sheet's columns, keyed by header text.
 * @see toXlsxTable
 */
export async function fromXlsxTable(
  data: ArrayBuffer | Uint8Array,
  options?: XlsxWorkbookOptions,
): Promise<ColumnarData> {
  const backend = xlsxTableImportBackend();
  if (!backend) throw missing_xlsx_backend("fromXlsxTable", "xlsx-import");
  try {
    options?.signal?.throwIfAborted();
    return await backend.fromXlsxTable(data, options);
  } catch (error) {
    throw xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-import",
      backend: backend.name,
      functionName: "fromXlsxTable",
    });
  }
}

/** Whether workbook import can be offered without loading an optional backend. */
export function hasXlsxWorkbookBackend(): boolean {
  return xlsxWorkbookBackend() !== null;
}

/**
 * Whether the export does more with the cells of a sheet than write them, which the engine does
 * without a copy. Then the snapshot has them as well.
 */
function cells_read_from(store: SheetwriteStore): (sheet: Sheet) => boolean {
  const { sheets, xlsxSource: source, dataModel: model } = store.getWorkbook();
  const is_checked =
    source !== undefined &&
    (!hasAdmittedXlsxSource(store) || source.graphs.some(({ dataModel: kept }) => kept));
  // A pivot table's part lists the values of its source, which may be another sheet.
  const has_pivot = sheets.some(({ pivots }) => (pivots?.length ?? 0) > 0);
  // The file gives such a table a row if its cells are free, or the workbook without the table.
  const has_empty_table = sheets.some(({ tables }) => tables?.some((one) => !tableHasDataRow(one)));
  if (model !== undefined || has_pivot || is_checked || has_empty_table) return () => true;

  return (sheet) =>
    isDashboard(sheet) ||
    (sheet.hyperlinks?.length ?? 0) > 0 ||
    sheet.tables?.some((table) => table.totalsRow) === true ||
    filterScopes(sheet).some(({ filters }) => filters.size > 0);
}

/** What an export writes: all of it is from one state of the workbook. */
interface ExportSource {
  readonly snapshot: WorkbookSnapshot;
  readonly context: XlsxWorkbookExportContext;
}

type StoreInput = Pick<Grid, "exportSnapshot">;

/**
 * Only a SheetwriteStore drops stale XLSX graphs as edits commit, so the
 * export is tracked only when core itself builds the snapshot from one, through
 * the class method that a caller cannot replace per instance. Custom stores,
 * look-alike objects and plain snapshots take the backend's fingerprint check.
 *
 * That snapshot is also marked as built here (`markStoreBuiltSnapshot`): the
 * store encodes every part as a fresh copy and the sheet views are copied
 * values, so the backend checks it with direct reads. Any other snapshot gets
 * the full check of data from outside.
 *
 * With `reads_store`, the export takes the cells from the store, and the snapshot
 * has only those of `cells_read_from`.
 */
function store_snapshot(
  input: StoreInput,
  store: SheetwriteStore,
  engine: StoreDataEngine,
  reads_store: boolean,
): WorkbookSnapshot {
  const take = () => SheetwriteStore.prototype.exportSnapshot.call(store);
  const snapshot = reads_store ? engine.withoutCells(cells_read_from(store), take) : take();
  // A Grid may show a different tab than the store's stored active sheet.
  const active_sheet: unknown =
    "getActiveSheet" in input && typeof input.getActiveSheet === "function"
      ? input.getActiveSheet()
      : undefined;
  const switched =
    typeof active_sheet === "string" &&
    active_sheet !== snapshot.workbook.activeSheet &&
    snapshot.sheets.some((sheet) => sheet.id === active_sheet);
  // And each sheet's active cell, zoom and split, which a grid keeps as view state.
  const viewed: WorkbookSnapshot = {
    ...snapshot,
    workbook: switched ? { ...snapshot.workbook, activeSheet: active_sheet } : snapshot.workbook,
    sheets: withSheetViews(input, snapshot.sheets),
  };
  markStoreBuiltSnapshot(viewed);
  return viewed;
}

/**
 * The snapshot of `store` with what only its engine can compute: the
 * rows AutoFilters hide, the spills, the formula values, the values of the
 * data model's calculated columns, the current output of worksheet pivots,
 * the static content of dashboards and the values of charts over pivots.
 * It runs in one step, so that no edit comes between two of them.
 */
function store_source(
  input: StoreInput,
  store: SheetwriteStore,
  engine: StoreDataEngine,
  reads_store: boolean,
): ExportSource {
  const snapshot = store_snapshot(input, store, engine, reads_store);
  const { sheets } = snapshot;
  const filtered_rows = auto_filtered_rows(store, sheets);
  // Excel's data model holds the values of its tables a second time.
  const model_engine = snapshot.workbook.dataModel ? engine : null;
  const spills = model_engine
    ? sheet_spills(model_engine, sheets)
    : new Map<SheetId, XlsxSpillExport[]>();
  const formula_values = model_engine
    ? sheet_formula_values(model_engine, sheets)
    : new Map<SheetId, XlsxFormulaValueExport[]>();
  const chart_views = cell_chart_views(store, sheets);
  const calculated_columns = calculated_column_values(engine, snapshot);
  const context: XlsxWorkbookExportContext = {
    sourceTracked: hasAdmittedXlsxSource(store),
    ...(chart_views.size > 0 ? { chartViews: chart_views } : {}),
    ...(filtered_rows.size > 0 ? { filteredRows: filtered_rows } : {}),
    ...(spills.size > 0 ? { spills } : {}),
    ...(formula_values.size > 0 ? { formulaValues: formula_values } : {}),
    ...(calculated_columns.size > 0 ? { calculatedColumns: calculated_columns } : {}),
    ...pivot_content(store, sheets),
  };
  if (!reads_store) return { snapshot, context };
  return { snapshot, context: { ...context, cells: new XlsxStoreCells(engine, snapshot) } };
}

/** The source of a snapshot that no live store gave. */
async function snapshot_source(snapshot: WorkbookSnapshot): Promise<ExportSource> {
  const filtered_rows = snapshot_filtered_rows(snapshot);
  const context = {
    ...(filtered_rows.size > 0 ? { filteredRows: filtered_rows } : {}),
    ...(await snapshot_pivot_content(snapshot)),
  };
  return { snapshot, context };
}

let dashboard_exports: typeof import("./dashboard/dashboard-export.js") | undefined;

async function load_dashboard_exports(): Promise<void> {
  dashboard_exports = await import("./dashboard/dashboard-export.js");
}

/** Starts loading what the export of `store` calls and isn't there yet. */
function missing_modules(store: SheetwriteStore, reads_store: boolean): Promise<void>[] {
  const workbook = store.getWorkbook();
  const { sheets } = workbook;
  const families: EngineFamily[] = reads_store ? ["xlsxExport", "xlsx"] : [];
  if (slopModelTableIds({ sheets, workbook }).size > 0) families.push(...MODEL_SAVE_FAMILIES);
  const missing = families.filter((family) => !isEngineFamilyLoaded(family));
  const loads = missing.length > 0 ? [loadEngineFamilies(missing)] : [];
  if (has_pivot_content(sheets) && dashboard_exports === undefined) {
    loads.push(load_dashboard_exports());
  }
  return loads;
}

/**
 * What the export of `input` writes: the workbook as it is when everything the export needs is
 * loaded and calculated. Later edits don't change it.
 */
async function export_source(
  input: WorkbookSnapshot | StoreInput,
  backend: XlsxWorkbookBackend,
  signal: AbortSignal | undefined,
): Promise<ExportSource> {
  if ("schemaVersion" in input) return snapshot_source(input);
  const store = "store" in input ? input.store : input;
  const engine = store instanceof SheetwriteStore ? storeEngine(store) : null;
  if (!(store instanceof SheetwriteStore) || engine === null) {
    return snapshot_source(input.exportSnapshot());
  }

  // Another backend knows nothing of the store's cells, so its snapshot has them all.
  const reads_store = backend.writesStoreCells === true;
  // An edit during a wait can need another module.
  for (;;) {
    await engine.modelRowsRead;
    await requestedFamiliesLoaded();
    signal?.throwIfAborted();
    throw_if_disposed(engine);
    const loads = missing_modules(store, reads_store);
    if (loads.length === 0) return store_source(input, store, engine, reads_store);
    await Promise.all(loads);
  }
}

function charts_pivots(sheets: readonly SheetSnapshot[]): boolean {
  return sheets.some((sheet) => sheet.charts?.some((chart) => chart.pivot !== undefined));
}

function has_pivot_content(sheets: readonly (Sheet | SheetSnapshot)[]): boolean {
  return sheets.some((sheet) => isDashboard(sheet) || (sheet.pivots?.length ?? 0) > 0);
}

/**
 * The output of worksheet pivots, the content of dashboards and the views of charts over pivots.
 * `load_dashboard_exports` comes first.
 */
function pivot_content(
  store: SheetwriteStore,
  sheets: readonly SheetSnapshot[],
): XlsxWorkbookExportContext {
  if (!has_pivot_content(sheets)) return {};
  if (dashboard_exports === undefined) throw new Error("the module for pivot output isn't loaded");
  const { pivotViewExports: pivot_view_exports, worksheetPivotExports: worksheet_pivot_exports } =
    dashboard_exports;
  const has_pivots = sheets.some((sheet) => !isDashboard(sheet) && (sheet.pivots?.length ?? 0) > 0);
  const has_views = sheets.some(isDashboard) || charts_pivots(sheets);
  return {
    ...(has_pivots ? { pivotOutputs: worksheet_pivot_exports(store) } : {}),
    ...(has_views ? pivot_view_exports(store) : {}),
  };
}

/**
 * {@link pivot_content} of a snapshot exported without a store, computed only
 * when a chart shows a pivot: the chart's part holds the pivot's values.
 */
async function snapshot_pivot_content(
  snapshot: WorkbookSnapshot,
): Promise<XlsxWorkbookExportContext> {
  if (!charts_pivots(snapshot.sheets)) return {};

  await Promise.all([loadEngineFamilies(["pivot"]), load_dashboard_exports()]);
  const store = SheetwriteStore.fromSnapshot(snapshot);
  try {
    return pivot_content(store, snapshot.sheets);
  } finally {
    store.dispose();
  }
}

/** Stops an export whose store was disposed, with its grid, while a module loaded. */
function throw_if_disposed(engine: StoreDataEngine): void {
  if (!engine.isDisposed) return;
  throw new SheetwriteError(
    "aborted",
    "xlsx-export",
    errorMessage("xlsx-export-store-disposed", "The store was disposed during the export"),
  );
}

/**
 * The values of each calculated column of the data model, by ID, which the
 * export writes into Excel's model. The pivot and DAX families come first.
 */
function calculated_column_values(
  engine: StoreDataEngine,
  snapshot: WorkbookSnapshot,
): Map<string, CellScalar[]> {
  const values = new Map<string, CellScalar[]>();
  for (const { id } of snapshot.workbook.dataModel?.calculatedColumns ?? []) {
    const column_values = engine.calculatedColumnValues(id);
    if (column_values !== undefined) values.set(id, column_values);
  }
  return values;
}

/** The view of each worksheet chart over cells, whose points the chart part caches. */
function cell_chart_views(
  store: SheetwriteStore,
  sheets: readonly SheetSnapshot[],
): Map<SheetId, Map<string, ChartView>> {
  const views = new Map<SheetId, Map<string, ChartView>>();
  for (const sheet of sheets) {
    if (isDashboard(sheet)) continue;
    for (const chart of sheet.charts ?? []) {
      if (chart.pivot !== undefined) continue;
      const view = resolveChartView(store, sheet.id, chart.id);
      if (view === null) continue;
      const sheet_views = views.get(sheet.id) ?? new Map<string, ChartView>();
      sheet_views.set(chart.id, view);
      views.set(sheet.id, sheet_views);
    }
  }
  return views;
}

/**
 * The rows the AutoFilters and table filters of a plain snapshot hide. Only
 * an engine can tell, so a store is built for this alone and disposed.
 * Excel stores those rows hidden, and shows every row of a file without
 * them (verified in Excel 16.0.20625 with a table filtered by its slicer).
 */
function snapshot_filtered_rows(snapshot: WorkbookSnapshot): Map<SheetId, number[]> {
  const filtered = snapshot.sheets.some((sheet) =>
    filterScopes(sheet).some((scope) => scope.filters.size > 0),
  );
  if (!filtered) return new Map();
  const store = SheetwriteStore.fromSnapshot(snapshot);
  try {
    return storeEngine(store) === null ? new Map() : auto_filtered_rows(store, snapshot.sheets);
  } finally {
    store.dispose();
  }
}

/**
 * The rows each sheet's AutoFilter and its tables' AutoFilters hide now,
 * which Excel stores as hidden rows.
 */
function auto_filtered_rows(
  store: SheetwriteStore,
  sheets: readonly SheetSnapshot[],
): Map<SheetId, number[]> {
  const hidden = new Map<SheetId, number[]>();
  for (const sheet of sheets) {
    const rows = new Set<number>();
    for (const { autoFilter: auto_filter, filters } of filterScopes(sheet)) {
      if (!auto_filter || filters.size === 0) continue;
      const { start, end } = autoFilterBody(auto_filter);
      for (let row = start; row <= end; row++) {
        if (store.viewRowOf(sheet.id, row) === null) rows.add(row);
      }
    }
    if (rows.size > 0)
      hidden.set(
        sheet.id,
        [...rows].sort((left, right) => left - right),
      );
  }
  return hidden;
}

/** Each worksheet's installed spills and their values, which Excel files keep in the covered cells. */
function sheet_spills(
  engine: StoreDataEngine,
  sheets: readonly SheetSnapshot[],
): Map<SheetId, XlsxSpillExport[]> {
  const spills = new Map<SheetId, XlsxSpillExport[]>();
  for (const sheet of sheets) {
    if (isDashboard(sheet)) continue;
    const ranges = engine.spillRanges(sheet.id);
    if (ranges.length === 0) continue;
    const entries: XlsxSpillExport[] = [];
    for (let index = 0; index < ranges.length; index += 4) {
      const [row = 0, col = 0, row_end = 0, col_end = 0] = ranges.subarray(index, index + 4);
      const cells: { row: number; col: number }[] = [];
      for (let r = row; r <= row_end; r++)
        for (let c = col; c <= col_end; c++) cells.push({ row: r, col: c });
      const values: CellScalar[] = engine
        .captureResolvedCells(sheet.id, cells)
        .map((cell) => cell.resolved);
      entries.push({ row, col, rows: row_end - row + 1, cols: col_end - col + 1, values });
    }
    spills.set(sheet.id, entries);
  }
  return spills;
}

/** The value of each worksheet formula, which Excel's data model stores for the tables it has. */
function sheet_formula_values(
  engine: StoreDataEngine,
  sheets: readonly SheetSnapshot[],
): Map<SheetId, XlsxFormulaValueExport[]> {
  const values = new Map<SheetId, XlsxFormulaValueExport[]>();
  for (const sheet of sheets) {
    if (isDashboard(sheet)) continue;
    const cells = sheet.cells.flatMap((block) =>
      block.cells
        .filter(({ value }) => value.kind === "formula")
        .map((cell) => ({
          row: block.startRow + cell.rowOffset,
          col: block.startCol + cell.colOffset,
        })),
    );
    if (cells.length === 0) continue;
    const resolved = engine.captureResolvedCells(sheet.id, cells);
    values.set(
      sheet.id,
      cells.map((cell, index) => ({ ...cell, value: resolved[index]?.resolved ?? null })),
    );
  }
  return values;
}

/**
 * Export the workbook as an XLSX file. All sheets are written and formulas are
 * kept, through the optional XLSX backend.
 *
 * @example
 * ```ts
 * import { xlsxAddon } from "@sheetwrite/xlsx";
 * import { initSheetwrite, toXlsxWorkbook, downloadBytes, type Grid } from "@sheetwrite/core";
 *
 * await initSheetwrite({ addons: [xlsxAddon()] });
 * async function download(grid: Grid) {
 *   const bytes = await toXlsxWorkbook(grid);
 *   downloadBytes(bytes, "workbook.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
 * }
 * ```
 * @param input - The workbook to write: a `WorkbookSnapshot`, or a grid or store. Its file has one
 *   state of the workbook, as it is once the export's modules are loaded and all formulas have
 *   their results; the user can go on editing. A plain snapshot with an active filter
 *   loads a temporary engine to find the rows the filter hides; a host with a
 *   live grid or store should export from it, which skips that step.
 * @param options - A signal that stops the export, resource limits, and a warning callback.
 * @returns The bytes of the `.xlsx` file.
 * @see fromXlsxWorkbook
 */
export async function toXlsxWorkbook(
  input: WorkbookSnapshot | Pick<Grid, "exportSnapshot">,
  options?: XlsxWorkbookOptions,
): Promise<Uint8Array> {
  const backend = xlsxWorkbookBackend();
  if (!backend) throw missing_xlsx_backend("toXlsxWorkbook", "xlsx-export");
  try {
    options?.signal?.throwIfAborted();
    const { snapshot, context } = await export_source(input, backend, options?.signal);
    try {
      return await backend.toXlsxWorkbook(snapshot, options, context);
    } finally {
      context.cells?.dispose();
    }
  } catch (error) {
    throw xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-export",
      backend: backend.name,
      functionName: "toXlsxWorkbook",
    });
  }
}

/**
 * Stream formula-preserving workbook XLSX with backpressure and cancellation.
 *
 * @param input - The workbook to write: a `WorkbookSnapshot`, or a grid or store. Its file has one
 *   state of the workbook, as it is once the export's modules are loaded and all formulas have
 *   their results; the user can go on editing. A plain snapshot with an active filter
 *   loads a temporary engine to find the rows the filter hides; a host with a
 *   live grid or store should export from it, which skips that step.
 * @param options - A signal that stops the export, resource limits, and a warning callback.
 * @returns The `.xlsx` file's bytes, produced as the stream is read; cancelling
 *   the stream stops the export.
 */
export function toXlsxWorkbookStream(
  input: WorkbookSnapshot | Pick<Grid, "exportSnapshot">,
  options?: XlsxWorkbookOptions,
): ReadableStream<Uint8Array> {
  const backend = xlsxWorkbookBackend();
  if (backend?.toXlsxWorkbookStream === undefined)
    throw missing_xlsx_backend("toXlsxWorkbookStream", "xlsx-export");
  const stream = backend.toXlsxWorkbookStream.bind(backend);
  const take_source = () => export_source(input, backend, options?.signal);
  async function* chunks(): AsyncGenerator<Uint8Array> {
    const { snapshot, context } = await take_source();
    try {
      yield* stream(snapshot, options, context);
    } finally {
      context.cells?.dispose();
    }
  }
  return readableBytes(chunks(), (error) =>
    xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-export",
      backend: backend.name,
      functionName: "toXlsxWorkbookStream",
    }),
  );
}

/**
 * Import a File/Blob. The whole file is read into memory.
 *
 * @param file - The `.xlsx` file, such as one picked through `<input type="file">`.
 * @param options - A signal that stops the import, resource limits, and a warning callback.
 * @returns A workbook snapshot of every sheet, with formulas kept, ready for
 *   the `snapshot` option of `createGrid`.
 */
export async function fromXlsxWorkbookFile(
  file: Blob,
  options?: XlsxWorkbookOptions,
): Promise<WorkbookSnapshot> {
  const backend = xlsxWorkbookBackend();
  if (!backend) throw missing_xlsx_backend("fromXlsxWorkbookFile", "xlsx-import");
  try {
    options?.signal?.throwIfAborted();
    if (backend.fromXlsxWorkbookFile) return await backend.fromXlsxWorkbookFile(file, options);

    // Custom workbook backends may only implement the required byte-array reader.
    const bytes = await file.arrayBuffer();
    options?.signal?.throwIfAborted();
    return await backend.fromXlsxWorkbook(bytes, options);
  } catch (error) {
    throw xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-import",
      backend: backend.name,
      functionName: "fromXlsxWorkbookFile",
    });
  }
}

/**
 * `fromXlsxWorkbookFile` for the grid's own File > Open, and for nothing
 * else: the snapshot goes from the backend to the store with no other code
 * between them. A backend with `readCheckedFile` reads the file and returns
 * its last step. That step validates the snapshot and wraps it as a check,
 * and the check is admitted for the one store that loads the snapshot next,
 * all in one synchronous run, so nothing else runs between the validation
 * and the admission. Whatever else comes back is validated by that store as
 * a snapshot from outside.
 */
export async function openXlsxWorkbookFile(
  file: Blob,
  options?: XlsxWorkbookOptions,
): Promise<WorkbookSnapshot> {
  const backend = xlsxWorkbookBackend();
  if (!backend?.readCheckedFile) return fromXlsxWorkbookFile(file, options);
  try {
    options?.signal?.throwIfAborted();
    const check = await backend.readCheckedFile(file, options);
    // The last step runs even after a cancel: only its result can free the cells.
    const snapshot = admitOpenedSnapshot(check());
    if (options?.signal?.aborted) discardOpenedSnapshot(snapshot);
    options?.signal?.throwIfAborted();
    return snapshot;
  } catch (error) {
    throw xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-import",
      backend: backend.name,
      functionName: "fromXlsxWorkbookFile",
    });
  }
}

/**
 * Import a workbook from an XLSX file. All sheets are read and formulas are
 * kept, through the optional XLSX backend.
 *
 * @example
 * ```ts
 * import { xlsxAddon } from "@sheetwrite/xlsx";
 * import { createGrid, fromXlsxWorkbook, initSheetwrite } from "@sheetwrite/core";
 *
 * async function openWorkbook(host: HTMLElement, file: File) {
 *   await initSheetwrite({ addons: [xlsxAddon()] });
 *   const snapshot = await fromXlsxWorkbook(await file.arrayBuffer());
 *   return await createGrid(host, { snapshot });
 * }
 * ```
 * @param data - The bytes of an `.xlsx` file.
 * @param options - A signal that stops the import, resource limits, and a warning callback.
 * @returns A workbook snapshot of every sheet, with formulas kept, ready for
 *   the `snapshot` option of `createGrid`.
 * @see toXlsxWorkbook
 */
export async function fromXlsxWorkbook(
  data: ArrayBuffer | Uint8Array,
  options?: XlsxWorkbookOptions,
): Promise<WorkbookSnapshot> {
  const backend = xlsxWorkbookBackend();
  if (!backend) throw missing_xlsx_backend("fromXlsxWorkbook", "xlsx-import");
  try {
    options?.signal?.throwIfAborted();
    return await backend.fromXlsxWorkbook(data, options);
  } catch (error) {
    throw xlsx_call_failure(error, options?.signal, {
      operation: "xlsx-import",
      backend: backend.name,
      functionName: "fromXlsxWorkbook",
    });
  }
}
