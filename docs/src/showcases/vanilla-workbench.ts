// Framework-free host integration for the /vanilla showcase.
//
// Everything that talks to @sheetwrite/core lives in this module as plain
// TypeScript + DOM: no React, no adapter, no wrapper component. It is written
// as the reference for hosts that own the whole lifecycle themselves —
// construction-bound options, chrome composition, teardown, and the neutral
// XLSX interchange all happen through the public core API.

import type {
  CellAddress,
  CreateGridOptions,
  DataSource,
  DataSourcePage,
  Grid,
  GridConfig,
  GridSettings,
  GridStartOptions,
  PagedStoreStats,
  Range,
  RowData,
  Selection,
  SheetId,
  Workbook,
  WorkbookSnapshot,
  XlsxWorkbookWarning,
  Style,
} from "@sheetwrite/core";
import {
  downloadBytes,
  fromXlsxWorkbook,
  IncompleteDataError,
  toXlsxWorkbook,
} from "@sheetwrite/core";
import {
  createGridController,
  type GridController,
  type GridControllerHandlers,
} from "@sheetwrite/core/adapter";
import {
  createFormulaBar,
  createNameBox,
  createSelectionStatus,
  createToolbar,
  type ShellPiece,
} from "@sheetwrite/core/shell";
import workerRendererUrl from "@sheetwrite/core/worker?worker&url";

import { installXlsx } from "../lib/addons.js";
import { errorText } from "../lib/errors.js";
import { fitColumnPixels, rowGutterWidth } from "./column-fit.js";
import {
  buildEngineData,
  createEngineWorkbook,
  ENGINE_AMOUNT_COLUMN,
  ENGINE_ROWS,
  ENGINE_SHEET_ID,
  ENGINE_SHEET_REF,
  ENGINE_THEME,
} from "./scenarios/engine.js";
import { pagedStatsOf } from "./scenarios/scale.js";
import type { RendererState, RenderingMode } from "./ui/rendering-mode.js";

/** The fixture sheet every non-imported mount hydrates. */
const WORKBENCH_SHEET: SheetId = ENGINE_SHEET_ID;
const SUMMARY_SHEET: SheetId = "summary";
/** Fixture size, re-exported so hosts read one module for the whole scenario. */
export const WORKBENCH_ROWS = ENGINE_ROWS;

const ENGINE_DATA = buildEngineData();

const XLSX_MIME = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PAGE_LATENCY_MS = 120;
const PAGED_STORAGE = { mode: "paged", chunkRows: 4096, cacheBytes: 16 * 1024 * 1024 } as const;
const PAGED_STATS_INTERVAL_MS = 500;

/** Construction-bound data path: eager columnar values or a lazy page source. */
export type WorkbenchDataMode = "columnar" | "paged";

/** Everything that requires a new Grid generation when it changes. */
export interface WorkbenchSpec {
  renderer: RenderingMode;
  data: WorkbenchDataMode;
  /** Hydrate an imported document instead of the revenue fixture. */
  snapshot?: WorkbookSnapshot;
}

/** Host callbacks fed exclusively from public grid events. */
export interface WorkbenchEvents {
  onActivity(message: string): void;
  onSelectionChange(selection: Selection | null): void;
  onRendererChange(state: RendererState): void;
  onPagedStats(stats: PagedStoreStats | null): void;
}

/** Disposable handle for one mounted grid generation. */
export interface Workbench {
  readonly grid: Grid;
  setReadOnly(readOnly: boolean): void;
  destroy(): void;
}

/** Fill the "Highlight cell" menu item paints; readers expect Undo to remove it. */
const HIGHLIGHT_FILL = "#f4c7fa";

function is_highlighted(style: Style | null | undefined): boolean {
  const fill = style?.fill;
  return fill !== undefined && "solid" in fill && fill.solid === HIGHLIGHT_FILL;
}

function cell_range(cell: CellAddress): Range {
  return { sheet: cell.sheet, start: { row: cell.row, col: cell.col }, end: cell };
}

/**
 * A highlight is a real cell fill, so it is one undoable edit like any other
 * formatting: Ctrl+Z removes it, and it survives export. Clearing restores the
 * cell's other formatting in the same transaction.
 */
function set_highlight(grid: Grid, cell: CellAddress, on: boolean): void {
  const { fill: _previous_fill, ...other_style } = grid.store.getCell(cell).style ?? {};
  const range = cell_range(cell);
  grid.applyTransaction({
    patches: on
      ? [{ op: "setRangeStyle", range, style: { fill: { solid: HIGHLIGHT_FILL } } }]
      : [
          { op: "setRangeStyle", range, style: null },
          { op: "setRangeStyle", range, style: other_style },
        ],
  });
}

function workbench_grid_config(events: WorkbenchEvents, grid: () => Grid | null): GridConfig {
  return {
    toolbar: false,
    contextMenu: (context) => {
      const cell = context.cell;
      const highlighted = cell !== null && is_highlighted(grid()?.store.getCell(cell).style);
      return [
        { id: "copy", action: "copy", label: "Copy value", shortcut: "copy" },
        { action: "separator" },
        {
          id: "highlight-cell",
          label:
            cell === null
              ? "Highlight cell"
              : highlighted
                ? `Clear highlight R${cell.row + 1} C${cell.col + 1}`
                : `Highlight cell R${cell.row + 1} C${cell.col + 1}`,
          visible: cell !== null,
          onClick(instance, target) {
            if (target === null) return;
            set_highlight(instance, target, !highlighted);
            events.onActivity(
              `${highlighted ? "Highlight cleared" : "Highlighted"} R${target.row + 1} C${target.col + 1} · Ctrl+Z undoes it`,
            );
          },
        },
        { action: "separator" },
        { action: "exportXlsx" },
      ];
    },
  };
}

/**
 * Serve the shared revenue fixture as cancellable async pages. The first
 * request resolves immediately so boot never paints an empty canvas; later
 * pages keep visible latency so lazy loading is observable. Every served
 * window is reported to the host: the page protocol belongs to it, not to
 * the grid.
 */
function create_revenue_page_source(on_served: (start: number, end: number) => void): DataSource {
  let first_request = true;
  return {
    capabilities: { columns: "windowed" },
    getRows({ start, end, columns, signal, revision }) {
      const { promise, resolve, reject } = Promise.withResolvers<DataSourcePage>();
      const requested_keys = columns.flatMap((band) => band.keys);
      const latency = first_request ? 0 : PAGE_LATENCY_MS;
      first_request = false;
      const timer = setTimeout(() => {
        const rows: RowData[] = [];
        for (let row = start; row < end; row++) {
          const page_row: RowData = {};
          for (const key of requested_keys) {
            page_row[key] = ENGINE_DATA.columns[key]?.[row] ?? null;
          }
          rows.push(page_row);
        }
        resolve({ start, columns, rows, revision });
        on_served(start, end);
      }, latency);
      signal.addEventListener(
        "abort",
        () => {
          clearTimeout(timer);
          reject(new DOMException("Datasource request aborted", "AbortError"));
        },
        { once: true },
      );
      return promise;
    },
  };
}

/** What the grid shows: an imported document, or the fixture as pages or as columns. */
function workbench_grid_options(
  spec: WorkbenchSpec,
  workbook: Workbook,
  settings: GridSettings & GridStartOptions,
  events: WorkbenchEvents,
): CreateGridOptions {
  if (spec.snapshot !== undefined) return { ...settings, snapshot: spec.snapshot };
  if (spec.data === "columnar") return { ...settings, workbook, data: ENGINE_DATA };
  return {
    ...settings,
    workbook,
    datasource: create_revenue_page_source((start, end) =>
      events.onActivity(
        `Rows ${(start + 1).toLocaleString()}–${end.toLocaleString()} served by the host page source`,
      ),
    ),
    datasourceStorage: PAGED_STORAGE,
  };
}

/**
 * Mount one grid generation plus its chrome into `host` and wire every
 * subscription. Rejects, with nothing left in `host`, when `signal` gives the
 * start up.
 *
 * The chrome is composed from the independently mountable shell pieces —
 * toolbar, name box, formula bar, selection status — attached around whichever
 * grid the spec asks for: eager columnar data, a paged datasource, or a
 * hydrated snapshot (the XLSX import path).
 */
export async function createWorkbench(
  host: HTMLElement,
  spec: WorkbenchSpec,
  events: WorkbenchEvents,
  signal: AbortSignal,
): Promise<Workbench> {
  const root = document.createElement("div");
  root.className = "sheetwrite-shell";

  const toolbar_row = document.createElement("div");
  toolbar_row.className = "sheetwrite-shell-row sheetwrite-shell-toolbar-row";

  const formula_row = document.createElement("div");
  formula_row.className = "sheetwrite-shell-row sheetwrite-shell-formula-row";

  const grid_host = document.createElement("div");
  grid_host.className = "sheetwrite-shell-grid";
  grid_host.setAttribute("aria-label", "Spreadsheet grid");

  const bottom_row = document.createElement("div");
  bottom_row.className = "sheetwrite-shell-row sheetwrite-shell-bottom-row";

  root.append(toolbar_row, formula_row, grid_host, bottom_row);
  host.appendChild(root);

  // Construction-bound options are decided here and only here. Changing
  // any of them means destroying this generation and creating a new one.
  // The menu reads cell fills from the live grid, which exists only after
  // construction; the getter keeps the config construction-bound.
  let live_grid: Grid | null = null;
  const base: GridSettings & GridStartOptions = {
    presentation: "data-grid",
    theme: ENGINE_THEME,
    config: workbench_grid_config(events, () => live_grid),
    renderer: spec.renderer,
    ...(spec.renderer === "worker" ? { workerUrl: workerRendererUrl } : {}),
    signal,
  };

  const workbook = createEngineWorkbook();
  for (const sheet of workbook.sheets) {
    const target =
      grid_host.clientWidth - rowGutterWidth(sheet.rowCount, ENGINE_THEME.rowHeaderWidth);
    const widths = fitColumnPixels(
      sheet.columns.map((column) => column.width),
      target,
      {
        minimumScale: 1,
        belowMinimum: "clamp",
        rounding: "ceil",
      },
    );
    sheet.columns.forEach((column, index) => {
      column.width = widths?.[index] ?? column.width;
    });
  }

  // A worker can fail while the grid starts, before this function has the
  // grid. The controller keeps such events and hands them over once it is there.
  events.onRendererChange({ requested: spec.renderer, active: spec.renderer, fallback: null });
  const handlers: GridControllerHandlers = {
    onRendererFallback: ({ error }) => {
      events.onRendererChange({
        requested: "worker",
        active: "canvas",
        fallback: errorText(error),
      });
      events.onActivity("Worker renderer unavailable — fell back to the main-thread canvas");
    },
    onSelectionChange: (selection) => events.onSelectionChange(selection),
    onGridChange: ({ transaction, source }) => {
      events.onActivity(
        `${transaction.patches.length} ${source} operation${transaction.patches.length === 1 ? "" : "s"} committed`,
      );
    },
    onMutationRejected: ({ issues }) => {
      events.onActivity(
        `${issues.length} operation${issues.length === 1 ? "" : "s"} rejected by policy`,
      );
    },
    onExportError: ({ error }) => {
      events.onActivity(`XLSX export failed: ${errorText(error)}`);
    },
    onDatasourceError: ({ request, error }) => {
      events.onActivity(`Page ${request.start}–${request.end} failed: ${errorText(error)}`);
    },
  };

  let controller: GridController;
  try {
    controller = await createGridController(
      grid_host,
      workbench_grid_options(spec, workbook, base, events),
      handlers,
    );
  } catch (error) {
    root.remove();
    throw error;
  }
  const { grid } = controller;
  live_grid = grid;
  if (spec.snapshot === undefined) grid.setFrozen(0, 1);

  // Paged allocation is observable: pages land asynchronously after
  // scrolls, so poll the cheap WASM stats read while this generation lives.
  let stats_timer: ReturnType<typeof setInterval> | null = null;
  let stop_scroll_report: (() => void) | null = null;
  if (spec.snapshot === undefined && spec.data === "paged") {
    const report = (): void => events.onPagedStats(pagedStatsOf(grid, WORKBENCH_SHEET));
    report();
    stats_timer = setInterval(report, PAGED_STATS_INTERVAL_MS);
    stop_scroll_report = grid.on("scroll", report);
  } else {
    events.onPagedStats(null);
  }

  const focus_grid = (): void => grid_host.focus();
  const pieces: ShellPiece[] = [];
  pieces.push(createToolbar(toolbar_row, grid));
  const name_box = createNameBox(formula_row, grid, { focusGrid: focus_grid });
  name_box.field.id = "namebox";
  pieces.push(name_box);

  const formula_bar = createFormulaBar(formula_row, grid, { focusGrid: focus_grid });
  formula_bar.field.id = "formula";
  pieces.push(formula_bar);
  pieces.push(createSelectionStatus(bottom_row, grid));

  let destroyed = false;
  return {
    grid,
    setReadOnly(read_only: boolean) {
      grid.setReadOnly(read_only);
      formula_bar.setReadOnly(read_only);
    },
    destroy() {
      if (destroyed) return;
      destroyed = true;
      if (stats_timer !== null) clearInterval(stats_timer);
      stop_scroll_report?.();
      for (const piece of pieces) piece.destroy();
      controller.destroy();
      root.remove();
    },
  };
}

/**
 * Add or activate a summary sheet with live cross-sheet formulas over the
 * fixture data.
 */
export function addSummarySheet(grid: Grid, hostWidth: number): SheetId {
  const existing = grid.store.getWorkbook().sheets.find((sheet) => sheet.id === SUMMARY_SHEET);
  if (existing !== undefined) {
    grid.setActiveSheet(SUMMARY_SHEET);
    return SUMMARY_SHEET;
  }

  const width = Math.max(600, hostWidth - 64);
  const result = grid.addSheet({
    id: SUMMARY_SHEET,
    name: "Summary",
    rowCount: 4,
    columns: [
      { key: "metric", header: "Metric", width: Math.ceil(width * 0.4) },
      { key: "count", header: "Accounts", width: Math.ceil(width * 0.25) },
      {
        key: "value",
        header: "ARR (USD)",
        width: Math.ceil(width * 0.35),
        numberFormat: "$#,##0.00",
      },
    ],
  });
  if (result.status !== "applied") {
    throw new Error(`Unable to add the summary sheet (${result.status})`);
  }
  const id = result.sheet;

  // One undoable commit: labels plus cross-sheet aggregate formulas.
  const range = `${ENGINE_SHEET_REF}!F1:F${ENGINE_ROWS}`;
  const rows: Array<[label: string, src: string]> = [
    ["Accounts", `=COUNT(${ENGINE_SHEET_REF}!A1:A${ENGINE_ROWS})`],
    ["Total ARR", `=SUM(${range})`],
    ["Average ARR", `=AVERAGE(${range})`],
    ["Top deal", `=MAX(${range})`],
  ];
  grid.applyTransaction({
    patches: rows.flatMap(([label, src], row) => [
      {
        op: "set",
        addr: { sheet: id, row, col: 0 },
        value: { kind: "literal", value: label },
      },
      {
        op: "set",
        addr: { sheet: id, row, col: row === 0 ? 1 : 2 },
        value: { kind: "formula", src },
      },
    ]),
  });

  grid.setActiveSheet(id);
  return id;
}

/**
 * Aggregate over the full ARR column (Rust scan). `aggregate` is a view
 * operation over the active sheet, so this activates the pipeline sheet
 * first when it exists. On a paged store with unvisited pages the engine
 * throws {@link IncompleteDataError} — hosts surface it through
 * {@link describeActionError} instead of guessing.
 */
export function totalRevenue(grid: Grid): number {
  const sheets = grid.store.getWorkbook().sheets;
  if (sheets.some((sheet) => sheet.id === WORKBENCH_SHEET)) {
    grid.setActiveSheet(WORKBENCH_SHEET);
  }
  return grid.aggregate(ENGINE_AMOUNT_COLUMN, "sum");
}

/**
 * Neutral workbook export: snapshot → XLSX bytes → browser download, after
 * the user confirms a save that loses what the opened file held. The byte
 * count, or undefined when the user cancels.
 */
export async function exportWorkbookXlsx(
  grid: Grid,
  filename: string,
): Promise<number | undefined> {
  await installXlsx();
  const warnings: XlsxWorkbookWarning[] = [];
  const bytes = await toXlsxWorkbook(grid, { onWarning: (warning) => warnings.push(warning) });
  if (!(await grid.confirmXlsxExport(warnings))) return undefined;
  downloadBytes(bytes, filename, XLSX_MIME);
  return bytes.byteLength;
}

/** Neutral workbook import: XLSX bytes → validated snapshot + fidelity warnings. */
export async function importWorkbookXlsx(
  data: ArrayBuffer | Uint8Array,
): Promise<{ snapshot: WorkbookSnapshot; warnings: string[] }> {
  await installXlsx();
  const warnings: string[] = [];
  const snapshot = await fromXlsxWorkbook(data, {
    onWarning: (warning) => warnings.push(warning.message),
  });
  return { snapshot, warnings };
}

/** Honest failure copy for view operations that need the full dataset. */
export function describeActionError(error: unknown): string {
  if (error instanceof IncompleteDataError) {
    return "Needs the full dataset — the paged store has only the visited pages loaded";
  }
  return errorText(error);
}
