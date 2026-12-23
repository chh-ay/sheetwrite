import { resolveChartView } from "./charts-live.js";
import { isDashboard } from "./dashboard.js";
import { hasCause, loadEngineFamilies, requestedFamiliesLoaded } from "./engine.js";
import { errorMessage } from "./error-text.js";
import { normalizeSheetwriteError, SheetwriteError } from "./errors.js";
import { readableBytes } from "./export-stream.js";
import { withSheetViews } from "./saved-sheet-views.js";
import {
  admitOpenedSnapshot,
  discardOpenedSnapshot,
  markStoreBuiltSnapshot,
} from "./snapshot-check.js";
import { SheetwriteStore } from "./store.js";
import { autoFilterBody, filterScopes } from "./store/autofilter.js";
import type { StoreDataEngine } from "./store/data-engine.js";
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
import { WorkbookChangedError } from "./xlsx-file.js";
import {
  xlsxTableExportBackend,
  xlsxTableImportBackend,
  xlsxWorkbookBackend,
} from "./xlsx-slots.js";
import { hasAdmittedXlsxSource } from "./xlsx-source.js";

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
  if (!backend?.toXlsxTableStream) throw missing_xlsx_backend("toXlsxTableStream", "xlsx-export");
  return readableBytes(backend.toXlsxTableStream(workbook, store, options), (error) =>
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

/** The border widths that Excel has too; any other is kept beside the file's own formats. */
const EXCEL_BORDER_WIDTHS = [undefined, 1, 2];

/**
 * Whether the export does more with the cells of a sheet than write them, which the engine does
 * without a copy. Then the snapshot has them as well.
 */
function cells_read_from(
  store: SheetwriteStore,
  engine: StoreDataEngine,
): (sheet: Sheet) => boolean {
  const { sheets, xlsxSource: source, dataModel: model } = store.getWorkbook();
  const is_checked =
    source !== undefined &&
    (!hasAdmittedXlsxSource(store) || source.graphs.some(({ dataModel: kept }) => kept));
  const has_other_width = engine
    .styleTable()
    .some(({ border }) =>
      Object.values(border ?? {}).some(({ width }) => !EXCEL_BORDER_WIDTHS.includes(width)),
    );
  // A pivot table's part lists the values of its source, which may be another sheet.
  const has_pivot = sheets.some(({ pivots }) => (pivots?.length ?? 0) > 0);
  if (model !== undefined || has_pivot || is_checked || has_other_width) return () => true;

  return (sheet) =>
    isDashboard(sheet) ||
    (sheet.hyperlinks?.length ?? 0) > 0 ||
    sheet.tables?.some((table) => table.totalsRow) === true ||
    filterScopes(sheet).some(({ filters }) => filters.size > 0);
}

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
function workbook_snapshot_of(
  input: WorkbookSnapshot | Pick<Grid, "exportSnapshot">,
  reads_store: boolean,
): {
  snapshot: WorkbookSnapshot;
  context: XlsxWorkbookExportContext;
  /** The store with an engine that built the snapshot, if any. */
  store?: SheetwriteStore;
} {
  if ("schemaVersion" in input) return { snapshot: input, context: {} };
  const store = "store" in input ? input.store : input;
  const engine = store instanceof SheetwriteStore ? storeEngine(store) : null;
  if (!(store instanceof SheetwriteStore) || engine === null) {
    return { snapshot: input.exportSnapshot(), context: {} };
  }

  const take = () => SheetwriteStore.prototype.exportSnapshot.call(store);
  const snapshot = reads_store ? engine.withoutCells(cells_read_from(store, engine), take) : take();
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
  return { snapshot: viewed, context: { sourceTracked: hasAdmittedXlsxSource(store) }, store };
}

/**
 * The export context with what only the store's engine can compute: the
 * rows AutoFilters hide, the spills, the formula values, the values of the
 * data model's calculated columns, the current output of worksheet pivots,
 * the static content of dashboards and the values of charts over pivots.
 * The pivot module loads only for a workbook with a pivot or a dashboard.
 */
async function with_engine_content(
  source: ReturnType<typeof workbook_snapshot_of>,
): Promise<XlsxWorkbookExportContext> {
  const store = source.store;
  if (store === undefined) {
    const filtered_rows = snapshot_filtered_rows(source.snapshot);
    return {
      ...source.context,
      ...(filtered_rows.size > 0 ? { filteredRows: filtered_rows } : {}),
      ...(await snapshot_pivot_content(source.snapshot)),
    };
  }
  const sheets = source.snapshot.sheets;
  const filtered_rows = auto_filtered_rows(store, sheets);
  const engine = storeEngine(store);
  // Excel's data model holds the values of its tables a second time.
  const model_engine = source.snapshot.workbook.dataModel ? engine : null;
  const spills = model_engine
    ? sheet_spills(model_engine, sheets)
    : new Map<SheetId, XlsxSpillExport[]>();
  const formula_values = model_engine
    ? sheet_formula_values(model_engine, sheets)
    : new Map<SheetId, XlsxFormulaValueExport[]>();
  const chart_views = cell_chart_views(store, sheets);
  const calculated_columns = await calculated_column_values(store, source.snapshot);
  const context = {
    ...source.context,
    ...(chart_views.size > 0 ? { chartViews: chart_views } : {}),
    ...(filtered_rows.size > 0 ? { filteredRows: filtered_rows } : {}),
    ...(spills.size > 0 ? { spills } : {}),
    ...(formula_values.size > 0 ? { formulaValues: formula_values } : {}),
    ...(calculated_columns.size > 0 ? { calculatedColumns: calculated_columns } : {}),
  };
  return { ...context, ...(await pivot_content(store, sheets)) };
}

function charts_pivots(sheets: readonly SheetSnapshot[]): boolean {
  return sheets.some((sheet) => sheet.charts?.some((chart) => chart.pivot !== undefined));
}

/** The output of worksheet pivots, the content of dashboards and the views of charts over pivots. */
async function pivot_content(
  store: SheetwriteStore,
  sheets: readonly SheetSnapshot[],
): Promise<XlsxWorkbookExportContext> {
  const pivots = sheets.some((sheet) => !isDashboard(sheet) && (sheet.pivots?.length ?? 0) > 0);
  const dashboards = sheets.some(isDashboard);
  if (!pivots && !dashboards) return {};

  const { pivotViewExports: pivot_view_exports, worksheetPivotExports: worksheet_pivot_exports } =
    await import("./dashboard/dashboard-export.js");
  // The store can be disposed, with its grid, while the module loads.
  throw_if_disposed(store);
  return {
    ...(pivots ? { pivotOutputs: worksheet_pivot_exports(store) } : {}),
    ...(dashboards || charts_pivots(sheets) ? pivot_view_exports(store) : {}),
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

  await loadEngineFamilies(["pivot"]);
  const store = SheetwriteStore.fromSnapshot(snapshot);
  try {
    return await pivot_content(store, snapshot.sheets);
  } finally {
    store.dispose();
  }
}

/** Stops an export whose store was disposed, with its grid, while a module loaded. */
function throw_if_disposed(store: SheetwriteStore): void {
  if (storeEngine(store)?.isDisposed) {
    throw new SheetwriteError(
      "aborted",
      "xlsx-export",
      errorMessage("xlsx-export-store-disposed", "The store was disposed during the export"),
    );
  }
}

/**
 * The values of each calculated column of the data model, by ID, which the
 * export writes into Excel's model. They need the pivot and DAX families.
 */
async function calculated_column_values(
  store: SheetwriteStore,
  snapshot: WorkbookSnapshot,
): Promise<Map<string, CellScalar[]>> {
  const values = new Map<string, CellScalar[]>();
  const columns = snapshot.workbook.dataModel?.calculatedColumns ?? [];
  if (columns.length === 0) return values;
  await loadEngineFamilies(["pivot", "dax"]);
  throw_if_disposed(store);
  const engine = storeEngine(store);
  for (const column of columns) {
    const column_values = engine?.calculatedColumnValues(column.id);
    if (column_values !== undefined) values.set(column.id, column_values);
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

/** An export that the user's edits restarted this often goes on from a copy of the cells. */
const RESTARTS_MAX = 2;

/** Waits for what the workbook's formulas and pivot tables still need to show their results. */
async function calculated(input: WorkbookSnapshot | Pick<Grid, "exportSnapshot">): Promise<void> {
  const store = "store" in input ? input.store : input;
  if (store instanceof SheetwriteStore) await storeEngine(store)?.modelRowsRead;
  await requestedFamiliesLoaded();
}

/** The bytes of one state of the workbook: an edit meanwhile restarts the export. */
async function unchanged_workbook_bytes(
  backend: XlsxWorkbookBackend,
  input: WorkbookSnapshot | Pick<Grid, "exportSnapshot">,
  options: XlsxWorkbookOptions | undefined,
): Promise<Uint8Array> {
  for (let restarts = 0; ; restarts++) {
    options?.signal?.throwIfAborted();
    await calculated(input);
    options?.signal?.throwIfAborted();
    const source = workbook_snapshot_of(input, restarts < RESTARTS_MAX);
    const { store } = source;
    const reads_store = store !== undefined && restarts < RESTARTS_MAX;
    let has_changed = false;
    const forget = store?.on("change", () => {
      has_changed = true;
    });
    try {
      const content = await with_engine_content(source);
      const context = reads_store ? { ...content, store } : content;
      const bytes = await backend.toXlsxWorkbook(source.snapshot, options, context);
      if (!reads_store || !has_changed) return bytes;
    } catch (error) {
      const is_change = hasCause(error, (cause) => cause instanceof WorkbookChangedError);
      if (!reads_store || !is_change || storeEngine(store)?.isDisposed) throw error;
    } finally {
      forget?.();
    }
  }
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
 * @param input - The workbook to write: a `WorkbookSnapshot`, or a grid, whose
 *   `exportSnapshot()` is called first. A plain snapshot with an active filter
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
    return await unchanged_workbook_bytes(backend, input, options);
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
 * @param input - The workbook to write: a `WorkbookSnapshot`, or a grid, whose
 *   `exportSnapshot()` is called first. A plain snapshot with an active filter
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
  if (!backend?.toXlsxWorkbookStream)
    throw missing_xlsx_backend("toXlsxWorkbookStream", "xlsx-export");
  const source = workbook_snapshot_of(input, false);
  const stream = backend.toXlsxWorkbookStream.bind(backend);
  async function* chunks(): AsyncGenerator<Uint8Array> {
    await calculated(input);
    // Bytes that are read can't be taken back, so a stream goes on from a copy of the cells.
    yield* stream(source.snapshot, options, await with_engine_content(source));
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
 *   `createGridFromSnapshot`.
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
 * import { fromXlsxWorkbook, createGridFromSnapshot, initSheetwrite } from "@sheetwrite/core";
 *
 * async function openWorkbook(host: HTMLElement, file: File) {
 *   await initSheetwrite({ addons: [xlsxAddon()] });
 *   const snapshot = await fromXlsxWorkbook(await file.arrayBuffer());
 *   return createGridFromSnapshot(host, snapshot);
 * }
 * ```
 * @param data - The bytes of an `.xlsx` file.
 * @param options - A signal that stops the import, resource limits, and a warning callback.
 * @returns A workbook snapshot of every sheet, with formulas kept, ready for
 *   `createGridFromSnapshot`.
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
