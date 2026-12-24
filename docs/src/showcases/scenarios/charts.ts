import { installXlsx } from "@docs/lib/addons.js";
import {
  colToA1,
  fromXlsxWorkbook,
  toXlsxWorkbook,
  type ChartDefinition,
  type ChartSeries,
  type DocumentOp,
  type Grid,
  type Range,
  type Workbook,
} from "@sheetwrite/core";

import { rowGutterWidth } from "../column-fit.js";
import { fitColumnsToHost, flashCells, markCells, openAtTopLeft } from "../lib/grid-view.js";
import type { LiveScenario } from "./live-scenario.js";
import { createListeners, mountShowcaseShell, requireApplied } from "./showcase-shell.js";

// The charts showcase: six months of sales by region and the margin, and one
// chart over them that the reader switches between Excel's chart types, dresses
// with chart elements, edits through its cells, and saves to .xlsx and opens
// again.

const SALES_SHEET = "sales";
const CHART_ID = "sales-chart";
const MONEY = "$#,##0";
const PERCENT = "0%";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun"] as const;
const REGIONS = [
  { name: "North", values: [84, 91, 78, 104, 118, 126] },
  { name: "South", values: [62, 70, 74, 69, 81, 88] },
  { name: "West", values: [48, 52, 59, 63, 60, 71] },
] as const;
const MARGINS = [0.31, 0.33, 0.29, 0.36, 0.38, 0.41] as const;
const HEADERS = ["Month", ...REGIONS.map((region) => region.name), "Margin"] as const;
const MARGIN_COL = REGIONS.length + 1;
const LAST_ROW = MONTHS.length;
const ROW_COUNT = 24;

/** The cell the edit step changes: North's June sales. */
const EDIT_CELL = { row: LAST_ROW, col: 1 } as const;
const EDIT_STEP = 45;

/** The chart types the reader switches between: a short name, and Excel's name in its Insert menus. */
export const CHART_TYPES = {
  combo: { label: "Combo", excel: "Clustered Column - Line on Secondary Axis" },
  stacked: { label: "Stacked column", excel: "Stacked Column" },
  percent: { label: "100% stacked", excel: "100% Stacked Column" },
  area: { label: "Stacked area", excel: "Stacked Area" },
  radar: { label: "Filled radar", excel: "Filled Radar" },
} as const;

export type ChartTypeId = keyof typeof CHART_TYPES;

/** Chart Elements › Legend's positions. */
export const LEGEND_POSITIONS = {
  bottom: "Bottom",
  top: "Top",
  right: "Right",
  left: "Left",
  none: "None",
} as const;

export type LegendId = keyof typeof LEGEND_POSITIONS;

/** The fixed value axis of the axis step: Format Axis › Bounds and Units. */
const FIXED_AXIS = { min: 0, max: 400, majorUnit: 100 } as const;

/** What the reader has set on the chart. */
interface ChartState {
  readonly type: ChartTypeId;
  readonly labels: boolean;
  readonly table: boolean;
  readonly legend: LegendId;
  readonly fixedAxis: boolean;
}

const FIRST_STATE: ChartState = {
  type: "combo",
  labels: false,
  table: false,
  legend: "bottom",
  fixedAxis: false,
};

/** The fixed axis as the step's label reads it. */
export const FIXED_AXIS_TEXT = `${FIXED_AXIS.min} to ${FIXED_AXIS.max}, every ${FIXED_AXIS.majorUnit}`;

/** The edited cell's A1 name and what the edit adds, for the step's label. */
export const EDIT = {
  cell: `${colToA1(EDIT_CELL.col)}${EDIT_CELL.row + 1}`,
  label: `${REGIONS[0].name}, ${MONTHS[LAST_ROW - 1]}`,
  step: EDIT_STEP,
} as const;

/** What saving to .xlsx and opening the file again kept. */
export interface RoundTrip {
  readonly bytes: number;
  /** The chart's parts that came back as they were saved. */
  readonly kept: readonly string[];
  /** The parts that came back different, or missing. */
  readonly changed: readonly string[];
}

export interface ChartsSnapshot extends ChartState {
  /** North's June sales before and after the last edit; null before one. */
  readonly edit: { readonly before: number; readonly after: number } | null;
  readonly roundTrip: RoundTrip | null;
}

export interface ChartsScenario extends LiveScenario<ChartsSnapshot> {
  /** Add to North's June sales, as typing over the cell would. */
  editSales(): void;
  /**
   * Mark the cell the edit changes until the returned function runs. North is
   * the chart's first series, which takes the accent the mark is drawn in.
   */
  markEdit(): () => void;
  setType(type: ChartTypeId): void;
  setLabels(on: boolean): void;
  setTable(on: boolean): void;
  setLegend(legend: LegendId): void;
  setFixedAxis(on: boolean): void;
  /** Save the workbook as .xlsx, open the file in the same grid and compare its chart. */
  roundTrip(): Promise<void>;
  reset(): void;
}

function column_range(sheet: string, col: number): Range {
  return { sheet, start: { row: 1, col }, end: { row: LAST_ROW, col } };
}

/** The region series, as columns, areas or radar shapes. */
function region_series(sheet: string): ChartSeries[] {
  return REGIONS.map((region, index) => ({
    name: region.name,
    values: column_range(sheet, index + 1),
    categories: column_range(sheet, 0),
  }));
}

/** The margin as a line on the secondary axis: the combo chart's second kind. */
function margin_series(sheet: string): ChartSeries {
  return {
    name: "Margin",
    kind: "line",
    secondaryAxis: true,
    values: column_range(sheet, MARGIN_COL),
    categories: column_range(sheet, 0),
    marker: { symbol: "circle", size: 6 },
  };
}

/** The chart's type: its kind, grouping, radar style and series. */
function chart_type(
  type: ChartTypeId,
  sheet: string,
): Pick<ChartDefinition, "kind" | "series"> &
  Partial<Pick<ChartDefinition, "grouping" | "radarFilled">> {
  switch (type) {
    case "combo":
      return { kind: "column", series: [...region_series(sheet), margin_series(sheet)] };
    case "stacked":
      return { kind: "column", grouping: "stacked", series: region_series(sheet) };
    case "percent":
      return { kind: "column", grouping: "percentStacked", series: region_series(sheet) };
    case "area":
      return { kind: "area", grouping: "stacked", series: region_series(sheet) };
    case "radar":
      return { kind: "radar", radarFilled: true, series: region_series(sheet) };
  }
}

/** The whole chart for a state: its type, then the elements the reader turned on. */
function chart_definition(
  state: ChartState,
  sheet: string,
  anchor: ChartDefinition["anchor"],
): ChartDefinition {
  // A data table and fixed bounds belong to charts with axes; the radar has neither.
  const has_axes = state.type !== "radar";
  const value_axis = state.fixedAxis && has_axes && state.type !== "percent" ? FIXED_AXIS : {};
  return {
    id: CHART_ID,
    title: "Sales by region",
    ...chart_type(state.type, sheet),
    legend: state.legend,
    ...(state.labels ? { dataLabels: { value: true } } : {}),
    ...(state.table && has_axes ? { dataTable: { legendKeys: true } } : {}),
    axes: {
      y: { ...value_axis, numberFormat: state.type === "percent" ? PERCENT : MONEY },
      ...(state.type === "combo" ? { y2: { numberFormat: PERCENT } } : {}),
    },
    anchor,
  };
}

/** The chart's parts the round trip compares, each as a short name and a comparable value. */
function chart_parts(chart: ChartDefinition | undefined): Record<string, string> {
  if (chart === undefined) return {};
  const series = chart.series.map((entry) =>
    [entry.kind ?? chart.kind, entry.secondaryAxis ? "secondary" : "primary"].join(" "),
  );
  return {
    "chart type": [chart.kind, chart.grouping ?? "", chart.radarFilled ? "filled" : ""].join(" "),
    series: series.join(", "),
    "data labels": String(chart.dataLabels?.value ?? false),
    "data table": String(chart.dataTable !== undefined),
    legend: chart.legend ?? "default",
    "axis bounds": [chart.axes?.y?.min, chart.axes?.y?.max, chart.axes?.y?.majorUnit].join(" "),
    title: chart.title ?? "",
  };
}

function compare_charts(saved: ChartDefinition | undefined, opened: ChartDefinition | undefined) {
  const before = chart_parts(saved);
  const after = chart_parts(opened);
  const kept: string[] = [];
  const changed: string[] = [];
  for (const [part, value] of Object.entries(before)) {
    (after[part] === value ? kept : changed).push(part);
  }
  return { kept, changed };
}

function sales_operations(): DocumentOp[] {
  const literal = (row: number, col: number, value: string | number): DocumentOp => ({
    op: "set",
    addr: { sheet: SALES_SHEET, row, col },
    value: { kind: "literal", value },
  });
  const operations: DocumentOp[] = HEADERS.map((header, col) => literal(0, col, header));
  MONTHS.forEach((month, index) => {
    const row = index + 1;
    operations.push(literal(row, 0, month));
    REGIONS.forEach((region, offset) =>
      operations.push(literal(row, offset + 1, region.values[index] ?? 0)),
    );
    operations.push(literal(row, MARGIN_COL, MARGINS[index] ?? 0));
  });
  operations.push(
    {
      op: "setRangeStyle",
      range: { sheet: SALES_SHEET, start: { row: 0, col: 0 }, end: { row: 0, col: MARGIN_COL } },
      style: { font: { bold: true } },
    },
    {
      op: "setRangeStyle",
      range: {
        sheet: SALES_SHEET,
        start: { row: 1, col: 1 },
        end: { row: LAST_ROW, col: REGIONS.length },
      },
      style: { numberFormat: { code: MONEY } },
    },
    {
      op: "setRangeStyle",
      range: column_range(SALES_SHEET, MARGIN_COL),
      style: { numberFormat: { code: PERCENT } },
    },
  );
  return operations;
}

/** Room the chart keeps from the cells and the grid's edges. */
const CHART_GAP_PX = 12;
/** Under this width the chart sits under the table; above it, beside the table. */
const MIN_CHART_BESIDE_PX = 360;
const MAX_CHART_WIDTH_PX = 640;
const CHART_HEIGHT_PX = 360;
/** On a phone the chart sits under the table and both fit the sized grid (ChartsStage `GRID_ROWS`). */
const NARROW_CHART_HEIGHT_PX = 224;
const SCROLLBAR_RESERVE_PX = 18;

const TABLE_WIDTHS: readonly number[] = [56, 64, 64, 64, 64];
const EMPTY_COLUMN_PX = 72;

/** The sales table's columns, fitted to a phone, and the chart's place beside or under it. */
function sales_layout(host_width: number) {
  const columns = TABLE_WIDTHS.map((width, index) => ({
    key: `c${index}`,
    header: colToA1(index),
    width,
  }));
  const usable = host_width - rowGutterWidth(ROW_COUNT) - SCROLLBAR_RESERVE_PX;
  const table_width = TABLE_WIDTHS.reduce((sum, width) => sum + width, 0);
  const beside = usable - table_width - 2 * CHART_GAP_PX >= MIN_CHART_BESIDE_PX;
  if (!beside) fitColumnsToHost(columns, host_width, ROW_COUNT);
  const chart_width = Math.min(usable - table_width - 2 * CHART_GAP_PX, MAX_CHART_WIDTH_PX);
  // A chart's anchor is a cell of the sheet, so the sheet has empty columns
  // under the chart, as many as reach past the grid's right edge.
  const empty_columns = beside ? Math.ceil((usable - table_width) / EMPTY_COLUMN_PX) + 1 : 1;
  for (let index = 0; index < empty_columns; index++) {
    const col = TABLE_WIDTHS.length + index;
    columns.push({ key: `c${col}`, header: colToA1(col), width: EMPTY_COLUMN_PX });
  }
  const anchor: ChartDefinition["anchor"] = beside
    ? {
        row: 0,
        col: TABLE_WIDTHS.length,
        offsetX: CHART_GAP_PX,
        offsetY: CHART_GAP_PX / 2,
        width: chart_width,
        height: CHART_HEIGHT_PX,
      }
    : {
        row: LAST_ROW + 1,
        col: 0,
        offsetX: CHART_GAP_PX / 2,
        offsetY: CHART_GAP_PX / 2,
        width: usable - CHART_GAP_PX,
        height: NARROW_CHART_HEIGHT_PX,
      };
  return { columns, anchor };
}

function sales_workbook(columns: Workbook["sheets"][number]["columns"]): Workbook {
  return {
    activeSheet: SALES_SHEET,
    sheets: [{ id: SALES_SHEET, name: "Sales", rowCount: ROW_COUNT, columns }],
  };
}

/** Mount the sales sheet and its chart in the spreadsheet, with the ribbon's chart tools. */
export function createChartsScenario(host: HTMLElement): ChartsScenario {
  const controller = new AbortController();
  const listeners = createListeners();
  let grid: Grid | null = null;
  let dispose = () => {};
  let clear_flash = () => {};
  let state = FIRST_STATE;
  let edit: ChartsSnapshot["edit"] = null;
  let round_trip: RoundTrip | null = null;
  // Opening a saved file gives the sheet the file's ID, so the chart follows it.
  let sheet = SALES_SHEET;
  const layout = sales_layout(host.clientWidth);

  const require_grid = (): Grid => {
    if (!grid) throw new Error("The chart is still loading");
    return grid;
  };

  /** The chart for the current state; an import may have renamed the sheet or the chart. */
  const draw = (current: Grid) => {
    const placed = current.getCharts(sheet)[0];
    if (placed !== undefined && placed.id !== CHART_ID) current.removeChart(placed.id, sheet);
    requireApplied(
      current.setChart(chart_definition(state, sheet, layout.anchor), sheet),
      "The chart",
    );
  };

  const update = (next: Partial<ChartState>) => {
    state = { ...state, ...next };
    draw(require_grid());
    listeners.notify();
  };

  const ready = (async () => {
    // Dynamic: the page shows that chart code stays out of the first chunk.
    const { chartsAddon: charts_addon } = await import("@sheetwrite/charts");
    const shell = await mountShowcaseShell(
      host,
      { workbook: sales_workbook(layout.columns) },
      controller.signal,
      [charts_addon()],
    );
    if (!shell) return;
    grid = shell.grid;
    requireApplied(grid.applyTransaction({ patches: sales_operations() }), "The sales table");
    draw(grid);
    openAtTopLeft(grid, { sheet, row: EDIT_CELL.row, col: EDIT_CELL.col });
    const stop_changes = grid.on("change", () => listeners.notify());
    dispose = () => {
      clear_flash();
      stop_changes();
      shell.dispose();
    };
  })();

  return {
    ready,
    subscribe: listeners.subscribe,
    snapshot() {
      return { ...state, edit, roundTrip: round_trip };
    },
    editSales() {
      const current = require_grid();
      const addr = { sheet, ...EDIT_CELL };
      const before = Number(current.store.getCell(addr).resolved ?? 0);
      const after = before + EDIT_STEP;
      requireApplied(
        current.applyTransaction({
          patches: [{ op: "set", addr, value: { kind: "literal", value: after } }],
        }),
        "The edit",
      );
      edit = { before, after };
      clear_flash();
      clear_flash = flashCells(current, [{ sheet, start: addr, end: addr }]);
      listeners.notify();
    },
    markEdit() {
      const addr = { sheet, ...EDIT_CELL };
      return markCells(require_grid(), [{ sheet, start: addr, end: addr }]);
    },
    setType: (type) => update({ type }),
    setLabels: (labels) => update({ labels }),
    setTable: (table) => update({ table }),
    setLegend: (legend) => update({ legend }),
    setFixedAxis: (fixed_axis) => update({ fixedAxis: fixed_axis }),
    async roundTrip() {
      const current = require_grid();
      await installXlsx();
      const saved = current.getCharts(sheet)[0];
      const bytes = await toXlsxWorkbook(current);
      const opened = await fromXlsxWorkbook(bytes);
      await current.importWorkbook(opened);
      sheet = current.getActiveSheet();
      const reopened = current.getCharts(sheet)[0];
      round_trip = { bytes: bytes.byteLength, ...compare_charts(saved, reopened) };
      listeners.notify();
    },
    reset() {
      const current = require_grid();
      state = FIRST_STATE;
      edit = null;
      round_trip = null;
      const addr = { sheet, ...EDIT_CELL };
      requireApplied(
        current.applyTransaction({
          patches: [
            {
              op: "set",
              addr,
              value: { kind: "literal", value: REGIONS[0].values[LAST_ROW - 1] ?? 0 },
            },
          ],
        }),
        "Start over",
      );
      draw(current);
      listeners.notify();
    },
    dispose() {
      controller.abort();
      dispose();
      grid = null;
    },
  };
}
