// The hero's workbook on the real engine: the shell's name box, formula bar
// and sheet tabs around one grid, with a chart over its revenues. HeroSheet.tsx
// loads this after the page's first paint.
import "@sheetwrite/core/styles.css";
import "@sheetwrite/core/shell.css";
import {
  type Style,
  type DocumentOp,
  type Grid,
  type Theme,
  type Workbook,
} from "@sheetwrite/core";
import { createSpreadsheetShell } from "@sheetwrite/core/shell";

import { observeSiteTheme } from "../../lib/site-theme.js";
import { whenStylesReady } from "../../lib/styles-ready.js";
import { siteGridTheme } from "../../showcases/site-grid-theme.js";
import {
  PLAN_CHART_GAP_PX,
  PLAN_CHART_ROWS,
  PLAN_CHART_TITLE,
  PLAN_EMPTY_COLUMN_PX,
  PLAN_HEADERS,
  PLAN_MIN_CHART_PX,
  PLAN_REGIONS,
  PLAN_ROW_HEADER_PX,
  PLAN_ROW_PX,
  PLAN_ROWS,
  PLAN_SELECTED,
  PLAN_TOTAL_LABEL,
  type PlanColumn,
  planChartWidth,
  planColumnWidths,
} from "./plan-sheet.js";

const PLAN_SHEET = "plan";
const TOTAL_ROW = PLAN_REGIONS.length + 1;
const CURRENCY = "$#,##0";
const HEADER_STYLE: Style = { font: { bold: true } };
const TOTAL_STYLE: Style = { font: { bold: true }, borders: { top: { style: "thin" } } };
const DATA_COLUMNS = PLAN_HEADERS.length;
/** Excel's Office theme with Sheetwrite's green as the first accent, so the chart matches the site. */
const WORKBOOK_THEME_COLORS = {
  dark1: "#000000",
  light1: "#ffffff",
  dark2: "#0e2841",
  light2: "#e8e8e8",
  accent1: "#27b386",
  accent2: "#4f8fd6",
  accent3: "#e8a33d",
  accent4: "#8b6fd1",
  accent5: "#d9667a",
  accent6: "#5bb8c9",
  hyperlink: "#467886",
  followedHyperlink: "#96607d",
} as const;
/** The sheet's formula cells: a revenue per region, then the two totals. */
const FORMULA_CELLS = [
  ...PLAN_REGIONS.map((_, index) => [index + 1, 3] as const),
  [TOTAL_ROW, 1],
  [TOTAL_ROW, 3],
] as const;
/** Events that commit an edit: a key, the end of a drag, a paste. */
const EDIT_START_EVENTS = ["keydown", "pointerup", "paste"] as const;
/**
 * A change that arrives later than this after the reader's last action was
 * not timed from it (an edit committed some other way), so no time is shown.
 */
const TIMED_EDIT_LIMIT_MS = 250;

/** What the engine did for the reader's last edit. */
export interface HeroSheetEdit {
  readonly edits: number;
  /** Formula cells whose result changed. */
  readonly formulas: number;
  /** From the action that committed the edit to the engine's change event; absent when not timed. */
  readonly ms?: number;
}

export interface HeroSheetLive {
  /** Whether the host had room for the chart beside the table. */
  readonly chart: boolean;
  destroy(): void;
}

/**
 * The plan's four columns, then empty ones at the grid's own width to one
 * past the sheet's far edge: as many as the grid would add by itself, declared
 * here because the chart is anchored in the first of them.
 */
function plan_workbook(host: HTMLElement): Workbook {
  const widths = planColumnWidths(host.clientWidth);
  const column = (key: PlanColumn) => ({ key, header: "", width: widths[key] });
  const empty_columns = Math.max(
    0,
    Math.ceil((host.clientWidth - PLAN_ROW_HEADER_PX) / PLAN_EMPTY_COLUMN_PX) + 1 - DATA_COLUMNS,
  );
  return {
    activeSheet: PLAN_SHEET,
    themeColors: WORKBOOK_THEME_COLORS,
    sheets: [
      {
        id: PLAN_SHEET,
        name: "Plan",
        rowCount: PLAN_ROWS,
        columns: [
          column("region"),
          column("units"),
          column("price"),
          column("revenue"),
          ...Array.from({ length: empty_columns }, (_, index) => ({
            key: `empty-${index}`,
            header: "",
            width: PLAN_EMPTY_COLUMN_PX,
          })),
        ],
      },
    ],
  };
}

function plan_operations(): DocumentOp[] {
  const literal = (row: number, col: number, value: string | number): DocumentOp => ({
    op: "set",
    addr: { sheet: PLAN_SHEET, row, col },
    value: { kind: "literal", value },
  });
  const formula = (row: number, col: number, src: string): DocumentOp => ({
    op: "set",
    addr: { sheet: PLAN_SHEET, row, col },
    value: { kind: "formula", src },
  });
  const style = (rows: [number, number], cols: [number, number], patch: Style): DocumentOp => ({
    op: "setRangeStyle",
    range: {
      sheet: PLAN_SHEET,
      start: { row: rows[0], col: cols[0] },
      end: { row: rows[1], col: cols[1] },
    },
    style: patch,
  });
  const ops: DocumentOp[] = PLAN_HEADERS.map((title, col) => literal(0, col, title));
  PLAN_REGIONS.forEach(([region, units, price], index) => {
    const row = index + 1;
    ops.push(
      literal(row, 0, region),
      literal(row, 1, units),
      literal(row, 2, price),
      formula(row, 3, `=B${row + 1}*C${row + 1}`),
    );
  });
  ops.push(
    literal(TOTAL_ROW, 0, PLAN_TOTAL_LABEL),
    formula(TOTAL_ROW, 1, `=SUM(B2:B${TOTAL_ROW})`),
    formula(TOTAL_ROW, 3, `=SUM(D2:D${TOTAL_ROW})`),
    style([0, 0], [0, 3], HEADER_STYLE),
    style([0, 0], [1, 3], { alignment: { horizontal: "right" } }),
    style([1, TOTAL_ROW], [2, 3], { numberFormat: { code: CURRENCY } }),
    style([TOTAL_ROW, TOTAL_ROW], [0, 3], TOTAL_STYLE),
  );
  return ops;
}

/** The site's grid theme with the page's row geometry. */
function plan_theme(host: HTMLElement): Partial<Theme> {
  return {
    ...siteGridTheme(host),
    rowHeight: PLAN_ROW_PX,
    headerHeight: PLAN_ROW_PX,
    rowHeaderWidth: PLAN_ROW_HEADER_PX,
  };
}

/** Places the revenue chart beside the table; false when the host has no room for it. */
function place_chart(grid: Grid, host: HTMLElement): boolean {
  const width = planChartWidth(host.clientWidth);
  if (width < PLAN_MIN_CHART_PX) return false;
  const column = (col: number) => ({
    sheet: PLAN_SHEET,
    start: { row: 1, col },
    end: { row: PLAN_REGIONS.length, col },
  });
  const placed = grid.setChart(
    {
      id: "revenue",
      kind: "column",
      title: PLAN_CHART_TITLE,
      legend: "none",
      anchor: {
        row: 0,
        col: DATA_COLUMNS,
        offsetX: PLAN_CHART_GAP_PX,
        offsetY: 0,
        width,
        height: PLAN_CHART_ROWS * PLAN_ROW_PX,
      },
      series: [{ name: "Revenue", values: column(3), categories: column(0) }],
    },
    PLAN_SHEET,
  );
  if (placed.status !== "applied") throw new Error(`The chart was not placed: ${placed.status}`);
  return true;
}

/**
 * Reports what the engine did for each edit: the formula cells whose result
 * changed, and the time from the action that committed the edit to the
 * engine's change event.
 */
function follow_edits(grid: Grid, host: HTMLElement, report: (edit: HeroSheetEdit) => void) {
  const formula_results = () =>
    FORMULA_CELLS.map(([row, col]) => grid.getCellText({ sheet: PLAN_SHEET, row, col }));
  let before = formula_results();
  let started = performance.now();
  const start_clock = () => {
    started = performance.now();
  };
  for (const type of EDIT_START_EVENTS) host.addEventListener(type, start_clock, { capture: true });
  const stop = grid.on("change", (event) => {
    const elapsed = performance.now() - started;
    const after = formula_results();
    const formulas = after.filter((text, index) => text !== before[index]).length;
    before = after;
    report({
      edits: event.changes.length,
      formulas,
      ms: elapsed <= TIMED_EDIT_LIMIT_MS ? elapsed : undefined,
    });
  });
  return () => {
    stop();
    for (const type of EDIT_START_EVENTS) {
      host.removeEventListener(type, start_clock, { capture: true });
    }
  };
}

/**
 * Mounts the plan workbook in `host`: four regions, a revenue formula per
 * row, totals, and a column chart of the revenues. Editing a unit count or a
 * price recalculates the row, the totals and the chart, and `onEdit` hears
 * what was recalculated. Rejects when `signal` gives the start up.
 */
export async function mountHeroSheet(
  host: HTMLElement,
  onEdit: (edit: HeroSheetEdit) => void,
  signal: AbortSignal,
): Promise<HeroSheetLive> {
  // Dynamic: chart code stays out of the first chunk.
  const [{ chartsAddon: charts_addon }] = await Promise.all([
    import("@sheetwrite/charts"),
    whenStylesReady(),
  ]);
  const shell = await createSpreadsheetShell(host, {
    grid: {
      workbook: plan_workbook(host),
      theme: plan_theme(host),
      engine: { addons: [charts_addon()] },
      signal,
    },
    toolbar: [],
  });
  const { grid } = shell;
  const applied = grid.applyTransaction({ patches: plan_operations() });
  if (applied.status !== "applied") {
    shell.destroy();
    throw new Error(`The plan sheet did not load: ${applied.status}`);
  }
  const chart = place_chart(grid, host);
  grid.setSelection({
    kind: "cell",
    addr: { sheet: PLAN_SHEET, row: PLAN_SELECTED.row, col: PLAN_SELECTED.col },
  });
  const unfollow = follow_edits(grid, host, onEdit);
  const unobserve = observeSiteTheme(() => shell.setTheme(plan_theme(host)));
  return {
    chart,
    destroy() {
      unobserve();
      unfollow();
      shell.destroy();
    },
  };
}
