import {
  initSheetwrite,
  type CellStyle,
  type DocumentOp,
  type Grid,
  type SavedQuery,
  type Theme,
  type Workbook,
} from "@sheetwrite/core";
import { dashboardsAddon } from "@sheetwrite/core/dashboards";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { createSpreadsheetShell, type SpreadsheetShell } from "@sheetwrite/core/shell";
import type { QuerySession } from "@sheetwrite/queries";

import { observeSiteTheme } from "../../lib/site-theme.js";
import { frameOnStart } from "../lib/first-view.js";
import { fitColumnsToHost, markCells } from "../lib/grid-view.js";
import { accentGridTheme, siteColorScheme, siteGridTheme } from "../site-grid-theme.js";

// A three-sheet sales workbook for the ribbon showcase: a ledger of orders, a
// summary that reads it through cross-sheet SUMIF formulas, and targets from a
// saved query, so every ribbon command has real numbers, dates and text to act on.

export const SALES_SHEET = "sales";
const SUMMARY_SHEET = "summary";
export const TARGETS_SHEET = "targets";
export const SALES_ROWS = 48;

const REGIONS = ["North", "South", "East", "West"] as const;
const REPS = ["Avery", "Blake", "Casey", "Devon", "Emery", "Finley"] as const;
const PRODUCTS = [
  ["Desk lamp", 39.5],
  ["Monitor arm", 89],
  ["Keyboard", 64.25],
  ["Webcam", 79.99],
  ["Headset", 112],
] as const;

/** Excel serial for 2 January 2026, the first order date. */
const FIRST_ORDER_SERIAL = 46024;
const DAYS_BETWEEN_ORDERS = 2;

const HEADER_STYLE: CellStyle = {
  bold: true,
  backgroundColor: "#e2efda",
  color: "#1f3d2b",
  border: { bottom: { color: "#5b8a6b", width: 1 } },
};
const TOTAL_STYLE: CellStyle = {
  bold: true,
  border: { top: { color: "#5b8a6b", width: 1 }, bottom: { color: "#5b8a6b", width: 2 } },
};

const CURRENCY = "$#,##0.00";
const SHARE = "0.0%";

const column = (key: string, header: string, width: number, type: "text" | "number" = "text") => ({
  key,
  header,
  width,
  type,
});

/** G3: the revenue of the second order, which the note explains. */
const SALES_NOTE_CELL = { sheet: SALES_SHEET, row: 2, col: 6 } as const;
const SALES_NOTE_TEXT = "Includes a 10% volume discount, approved by Maya.";

/** Workbook schema: both sheets, with Excel-like widths. Values arrive as operations. */
export function salesWorkbook(): Workbook {
  return {
    activeSheet: SALES_SHEET,
    sheets: [
      {
        id: SALES_SHEET,
        name: "Sales",
        // Header, orders, and one empty row where AutoSum can total a column.
        rowCount: SALES_ROWS + 2,
        columns: [
          column("date", "Date", 96, "number"),
          column("region", "Region", 88),
          column("rep", "Rep", 88),
          column("product", "Product", 120),
          column("units", "Units", 72, "number"),
          column("price", "Unit price", 96, "number"),
          column("revenue", "Revenue", 112, "number"),
        ],
        // One note, so the amber corner and its hover card have something to show.
        notes: [{ addr: SALES_NOTE_CELL, text: SALES_NOTE_TEXT }],
      },
      {
        id: SUMMARY_SHEET,
        name: "Summary",
        rowCount: REGIONS.length + 2,
        columns: [
          column("region", "Region", 112),
          column("units", "Units", 88, "number"),
          column("revenue", "Revenue", 120, "number"),
          column("share", "Share", 88, "number"),
        ],
      },
      {
        id: TARGETS_SHEET,
        name: "Targets",
        rowCount: REGIONS.length + 2,
        columns: [column("region", "Region", 112), column("target", "Target", 120, "number")],
      },
    ],
  };
}

const literal = (sheet: string, row: number, col: number, value: string | number): DocumentOp => ({
  op: "set",
  addr: { sheet, row, col },
  value: { kind: "literal", value },
});

const formula = (sheet: string, row: number, col: number, src: string): DocumentOp => ({
  op: "set",
  addr: { sheet, row, col },
  value: { kind: "formula", src },
});

const style = (
  sheet: string,
  rows: [number, number],
  cols: [number, number],
  patch: CellStyle,
): DocumentOp => ({
  op: "setRangeStyle",
  range: {
    sheet,
    start: { row: rows[0], col: cols[0] },
    end: { row: rows[1], col: cols[1] },
  },
  style: patch,
});

/** One order per row; deterministic so tests and screenshots are stable. */
function sales_order(index: number) {
  const product = PRODUCTS[(index * 3) % PRODUCTS.length] ?? PRODUCTS[0];
  return {
    serial: FIRST_ORDER_SERIAL + index * DAYS_BETWEEN_ORDERS,
    region: REGIONS[index % REGIONS.length] ?? REGIONS[0],
    rep: REPS[(index * 5) % REPS.length] ?? REPS[0],
    product: product[0],
    units: 2 + ((index * 7) % 23),
    price: product[1],
  };
}

/** Every value, formula and style both sheets start with, as one transaction. */
export function salesOperations(): DocumentOp[] {
  const ops: DocumentOp[] = [];
  const last_sales_row = SALES_ROWS + 1;

  ["Date", "Region", "Rep", "Product", "Units", "Unit price", "Revenue"].forEach((title, col) =>
    ops.push(literal(SALES_SHEET, 0, col, title)),
  );
  for (let index = 0; index < SALES_ROWS; index += 1) {
    const row = index + 1;
    const order = sales_order(index);
    ops.push(
      literal(SALES_SHEET, row, 0, order.serial),
      literal(SALES_SHEET, row, 1, order.region),
      literal(SALES_SHEET, row, 2, order.rep),
      literal(SALES_SHEET, row, 3, order.product),
      literal(SALES_SHEET, row, 4, order.units),
      literal(SALES_SHEET, row, 5, order.price),
      // Sheet rows are 1-based in formulas: data row `row` is spreadsheet row row + 1.
      formula(SALES_SHEET, row, 6, `=E${row + 1}*F${row + 1}`),
    );
  }
  ops.push(
    style(SALES_SHEET, [0, 0], [0, 6], HEADER_STYLE),
    style(SALES_SHEET, [1, SALES_ROWS], [0, 0], { numberFormat: "m/d/yyyy" }),
    style(SALES_SHEET, [1, SALES_ROWS], [5, 6], { numberFormat: CURRENCY }),
  );

  const regions = `Sales!$B$2:$B$${last_sales_row}`;
  const total_row = REGIONS.length + 1;
  ["Region", "Units", "Revenue", "Share"].forEach((title, col) =>
    ops.push(literal(SUMMARY_SHEET, 0, col, title)),
  );
  REGIONS.forEach((region, index) => {
    const row = index + 1;
    const cell = row + 1;
    ops.push(
      literal(SUMMARY_SHEET, row, 0, region),
      formula(SUMMARY_SHEET, row, 1, `=SUMIF(${regions},A${cell},Sales!$E$2:$E$${last_sales_row})`),
      formula(SUMMARY_SHEET, row, 2, `=SUMIF(${regions},A${cell},Sales!$G$2:$G$${last_sales_row})`),
      formula(SUMMARY_SHEET, row, 3, `=C${cell}/$C$${total_row + 1}`),
    );
  });
  ops.push(
    literal(SUMMARY_SHEET, total_row, 0, "Total"),
    formula(SUMMARY_SHEET, total_row, 1, `=SUM(B2:B${total_row})`),
    formula(SUMMARY_SHEET, total_row, 2, `=SUM(C2:C${total_row})`),
    formula(SUMMARY_SHEET, total_row, 3, `=SUM(D2:D${total_row})`),
    style(SUMMARY_SHEET, [0, 0], [0, 3], HEADER_STYLE),
    style(SUMMARY_SHEET, [1, total_row], [2, 2], { numberFormat: CURRENCY }),
    style(SUMMARY_SHEET, [1, total_row], [3, 3], { numberFormat: SHARE }),
    style(SUMMARY_SHEET, [total_row, total_row], [0, 3], TOTAL_STYLE),
  );
  return ops;
}

/**
 * Regional targets as the host's source would serve them. The page has no
 * network source: the host fetch callback returns these bytes, so Data ›
 * Refresh All runs the saved query without a request.
 */
const TARGETS_CSV = "Region,Target\nNorth,52000\nSouth,48000\nEast,61000\nWest,0\n";

/** A saved query with an output table, so the Data tab's query commands have work. */
const TARGETS_QUERY: SavedQuery = {
  id: "regional-targets",
  name: "Regional targets",
  source: {
    kind: "csv",
    sourceId: "regional-targets",
    columns: [
      { id: "region", name: "Region", type: "text" },
      { id: "target", name: "Target", type: "number" },
    ],
  },
  steps: [{ kind: "filter", predicate: { kind: "compare", column: "target", op: "gt", value: 0 } }],
  output: {
    table: "regional-targets",
    tableName: "Targets",
    anchor: { sheet: TARGETS_SHEET, row: 0, col: 0 },
  },
};

/** Saves and runs the targets query through the grid's query session. */
async function load_targets(session: QuerySession): Promise<void> {
  const defined = session.define(TARGETS_QUERY);
  if (defined.status !== "applied")
    throw new Error(`The targets query was not saved: ${defined.status}`);
  const refreshed = await session.refreshAll();
  if (refreshed.status !== "applied")
    throw new Error(`The targets query did not load: ${refreshed.status}`);
}

/** The two totals the try bar reads: the AutoSum under Revenue, and the Summary sheet's. */
export interface SpreadsheetTotals {
  /** The cell under the last order, empty until the reader runs AutoSum. */
  readonly autoSum: string;
  readonly summary: string;
}

/** A color for each of the site's schemes. */
export interface SchemeColor {
  readonly light: string;
  readonly dark: string;
}

export interface SpreadsheetScenario {
  readonly ready: Promise<void>;
  grid(): Grid | null;
  /** Select the Revenue column's orders, ready for AutoSum. */
  selectRevenue(): void;
  /** Mark the orders of the Revenue or the Unit price column until the returned function runs. */
  markColumn(column: "revenue" | "price"): (() => void) | undefined;
  totals(): SpreadsheetTotals;
  /**
   * Paint the grid's controls and selection with `accent` (`Theme.accent`,
   * `selectionBorder`, `selection` and `highlight`) in the site's light or
   * dark scheme, or with the site's accent for `null`. It follows the site's
   * light and dark switch.
   */
  setAccent(accent: SchemeColor | null): void;
  /** The `Theme.accent` the grid paints with now, as a CSS color. */
  accent(): string;
  dispose(): void;
}

/** Revenue's column, and the row under the last order where AutoSum writes. */
const REVENUE_COL = 6;
/** Unit price's column, which the Change a price step names. */
const PRICE_COL = 5;
const AUTOSUM_ROW = SALES_ROWS + 1;
/** The Summary sheet's revenue total: the row after the regions, Revenue column. */
const SUMMARY_TOTAL = { sheet: SUMMARY_SHEET, row: REGIONS.length + 1, col: 2 } as const;

/**
 * Mount the full shell (ribbon, name box, formula bar, grid, sheet tabs,
 * status) with the sales workbook, and keep it on the site's light or dark
 * theme. Public API only.
 */
export function createSpreadsheetScenario(host: HTMLElement): SpreadsheetScenario {
  let shell: SpreadsheetShell | null = null;
  let disposed = false;
  let stop_framing: (() => void) | undefined;
  let accent_override: SchemeColor | null = null;
  const grid_theme = (): Partial<Theme> => {
    const theme = siteGridTheme();
    return accent_override === null
      ? theme
      : { ...theme, ...accentGridTheme(accent_override[siteColorScheme()]) };
  };

  const ready = (async () => {
    // The query and chart packages are separate chunks. The query engine and
    // WASM load once this page's grid exists, and only this grid gets a
    // source, so other pages' grids have no query session. The chart package
    // draws the charts that Insert › Chart adds.
    const [
      { queriesAddon: queries_addon, querySessionOf: query_session_of },
      { chartsAddon: charts_addon },
    ] = await Promise.all([import("@sheetwrite/queries"), import("@sheetwrite/charts")]);
    await initSheetwrite({
      addons: [dashboardsAddon(), pivotsAddon(), queries_addon(), charts_addon()],
    });
    if (disposed) return;
    const workbook = salesWorkbook();
    for (const sheet of workbook.sheets) {
      fitColumnsToHost(sheet.columns, host.clientWidth, sheet.rowCount ?? SALES_ROWS);
    }
    shell = createSpreadsheetShell(host, {
      ribbon: { mode: "auto" },
      grid: {
        workbook,
        theme: grid_theme(),
        config: { keyboardSettings: true },
        addons: {
          queries: {
            fetchSource: async () => ({
              kind: "bytes",
              bytes: new TextEncoder().encode(TARGETS_CSV),
            }),
          },
        },
      },
    });
    stop_framing = frameOnStart(shell.grid, host);
    const result = shell.grid.applyTransaction({ patches: salesOperations() });
    if (result.status === "rejected") {
      throw new Error(
        `The sales workbook did not load: ${result.issues[0]?.message ?? "rejected"}`,
      );
    }
    if (result.status !== "applied")
      throw new Error(`The sales workbook did not load: ${result.status}`);
    shell.grid.setSelection({ kind: "cell", addr: { sheet: SALES_SHEET, row: 1, col: 6 } });
    await load_targets(await query_session_of(shell.grid));
  })();

  const stop_theme = observeSiteTheme(() => shell?.setTheme(grid_theme()));

  return {
    ready,
    grid: () => shell?.grid ?? null,
    selectRevenue() {
      shell?.grid.setActiveSheet(SALES_SHEET);
      shell?.grid.setSelection({
        kind: "range",
        range: {
          sheet: SALES_SHEET,
          start: { row: 1, col: REVENUE_COL },
          end: { row: SALES_ROWS, col: REVENUE_COL },
        },
      });
    },
    markColumn(column) {
      if (!shell) return undefined;
      const col = column === "revenue" ? REVENUE_COL : PRICE_COL;
      return markCells(shell.grid, [
        { sheet: SALES_SHEET, start: { row: 1, col }, end: { row: SALES_ROWS, col } },
      ]);
    },
    totals() {
      const grid = shell?.grid;
      if (!grid) return { autoSum: "", summary: "" };
      return {
        autoSum: grid.getCellText({ sheet: SALES_SHEET, row: AUTOSUM_ROW, col: REVENUE_COL }),
        summary: grid.getCellText(SUMMARY_TOTAL),
      };
    },
    setAccent(accent) {
      accent_override = accent;
      shell?.setTheme(grid_theme());
    },
    accent() {
      return grid_theme().accent ?? "";
    },
    dispose() {
      disposed = true;
      stop_framing?.();
      stop_theme();
      shell?.destroy();
      shell = null;
    },
  };
}
