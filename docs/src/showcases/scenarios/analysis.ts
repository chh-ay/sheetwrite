import { observeSiteTheme } from "@docs/lib/site-theme.js";
import { whenStylesReady } from "@docs/lib/styles-ready.js";
import { frameOnStart } from "@docs/showcases/lib/first-view.js";
import { fitColumnsToHost } from "@docs/showcases/lib/grid-view.js";
import {
  buildStoryOrders,
  DIP_REGION,
  PRICE_CHANGE_MONTH,
  STORY_COMPANY,
  STORY_REGIONS,
  type StoryOrders,
} from "@docs/showcases/scenarios/orders-story.js";
import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import {
  type CellAddress,
  type CellScalar,
  type ChartDefinition,
  type ColumnarData,
  dateToSerial,
  type Grid,
  PIVOT_GROUP_FIELD_BASE,
  type PivotDefinition,
  type PivotResultView,
  type SheetSlicer,
  type Workbook,
} from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { createSpreadsheetShell, type SpreadsheetShell } from "@sheetwrite/core/shell";

// The analysis showcase: one orders sheet, a pivot of revenue by month and
// region on a summary sheet, and a PivotChart of that pivot. An edit to an
// order moves the pivot, and the pivot moves the chart. A Quarterly mix sheet
// holds a second pivot as Excel users build one, with its own PivotChart:
// dates grouped into years and quarters, % of Column Total, a Region report
// filter and the tabular layout.

export const ORDERS_SHEET = "orders";
export const SUMMARY_SHEET = "summary";
export const MIX_SHEET = "mix";
export const PIVOT_ID = "revenue-by-month";
export const CHART_ID = "revenue-trend";
export const MIX_PIVOT_ID = "quarterly-mix";
export const MIX_CHART_ID = "quarterly-mix-chart";

/** Orders columns in sheet order; the index of each is its pivot field index. */
const ORDER_COLUMNS = [
  { key: "order", header: "Order", width: 96 },
  { key: "date", header: "Date", width: 104, numberFormat: "yyyy-mm-dd" },
  { key: "month", header: "Month", width: 88, numberFormat: "mmm yyyy" },
  { key: "region", header: "Region", width: 96 },
  { key: "product", header: "Product", width: 132 },
  { key: "channel", header: "Channel", width: 88 },
  { key: "account", header: "Account", width: 176 },
  { key: "units", header: "Units", width: 72, numberFormat: "#,##0" },
  { key: "price", header: "Unit price", width: 96, numberFormat: "$#,##0.00" },
  { key: "revenue", header: "Revenue", width: 112, numberFormat: "$#,##0" },
] as const;

type OrderColumnKey = (typeof ORDER_COLUMNS)[number]["key"];

const field = (key: OrderColumnKey): number =>
  ORDER_COLUMNS.findIndex((column) => column.key === key);

export const DATE_FIELD = field("date");
export const MONTH_FIELD = field("month");
export const REGION_FIELD = field("region");
export const PRODUCT_FIELD = field("product");
export const CHANNEL_FIELD = field("channel");
export const REVENUE_FIELD = field("revenue");
export const REGION_SLICER_ID = "region-slicer";
export const DATE_TIMELINE_ID = "date-timeline";

/** One header row above the orders. */
const HEADER_ROWS = 1;
const REVENUE_FORMAT = "$#,##0";

/**
 * Summary columns: the pivot's labels, four regions and the total, then room
 * for the chart. The label column fits "Row Labels" and its filter button,
 * as Excel's autofit does.
 */
const SUMMARY_COLUMNS = 16;
const SUMMARY_ROWS = 64;
const SUMMARY_LABEL_WIDTH = 110;
const SUMMARY_VALUE_WIDTH = 84;
/** The first value column fits "Column Labels" and its filter button. */
const SUMMARY_COLUMN_LABELS_WIDTH = 112;

/**
 * The chart starts 12 px right of the pivot's last column. 400 px shows 24
 * months and, with the pivot, fits the workspace beside the side panel at a
 * 1280 px window.
 */
const CHART_GAP_PX = 12;
const CHART_WIDTH = 400;
const CHART_HEIGHT = 340;
/**
 * Clear cells right of the chart, where a selected chart shows its own
 * buttons (Chart Elements, 46 px with its margin, at any zoom): 96 px of sheet
 * holds them at the 60% the sheet may open at, clear of the slicer.
 */
const CHART_TOOLS_ROOM_PX = 96;
/** Default grid row height, which places the slicers below the chart. */
const SUMMARY_ROW_PX = 20;
const SLICER_WIDTH = 180;
const SLICER_HEIGHT = 200;
/** Right of the chart, the timeline fits the space left at 1440 px and scrolls its band. */
const TIMELINE_WIDTH = 280;
const TIMELINE_HEIGHT = 140;
/** Stacked on a touch screen, 44 px targets need taller objects. */
const STACKED_SLICER_HEIGHT = 260;
const STACKED_TIMELINE_HEIGHT = 200;
/** Below this host width the slicers stack under the pivot instead of beside it. */
const STACKED_WIDTH = 720;
/** The quarterly mix sheet: its pivot from A1, as Excel places report filters, and its chart beside it. */
const MIX_ROWS = 24;
const MIX_COLUMNS = 14;
const MIX_COLUMN_WIDTH = 96;
const MIX_CHART_WIDTH = 440;

/** The date serial of an ISO `YYYY-MM-DD` date, or of the first day of a `YYYY-MM` month. */
function iso_serial(iso: string): number {
  const [year = 0, month = 1, day = 1] = iso.split("-").map(Number);
  return dateToSerial(new Date(Date.UTC(year, month - 1, day)));
}

/**
 * The orders as the grid's columnar data, with the header row first. Dates
 * and months are date serials, so the pivot groups real dates and shows each
 * month in the Month column's `mmm yyyy` format.
 */
export function ordersData(orders: StoryOrders): ColumnarData {
  const with_header = (header: string, values: ArrayLike<CellScalar>): CellScalar[] => [
    header,
    ...Array.from(values),
  ];
  const columns: Record<OrderColumnKey, CellScalar[]> = {
    order: with_header("Order", orders.orderId),
    date: with_header("Date", orders.date.map(iso_serial)),
    month: with_header("Month", orders.month.map(iso_serial)),
    region: with_header("Region", orders.region),
    product: with_header("Product", orders.product),
    channel: with_header("Channel", orders.channel),
    account: with_header("Account", orders.account),
    units: with_header("Units", orders.units),
    price: with_header("Unit price", orders.unitPrice),
    revenue: with_header("Revenue", orders.revenue),
  };

  return { rowCount: orders.rowCount + HEADER_ROWS, columns };
}

/** Both sheets; the orders arrive as columnar data, the summary as a pivot and a chart. */
export function analysisWorkbook(orders: StoryOrders): Workbook {
  return {
    activeSheet: ORDERS_SHEET,
    sheets: [
      {
        id: ORDERS_SHEET,
        name: "Orders",
        rowCount: orders.rowCount + HEADER_ROWS,
        frozenRows: HEADER_ROWS,
        columns: ORDER_COLUMNS.map((column) => ({ ...column })),
      },
      {
        id: SUMMARY_SHEET,
        name: "Summary",
        rowCount: SUMMARY_ROWS,
        columns: Array.from({ length: SUMMARY_COLUMNS }, (_, index) => ({
          key: `c${index}`,
          header: "",
          width:
            index === 0
              ? SUMMARY_LABEL_WIDTH
              : index === 1
                ? SUMMARY_COLUMN_LABELS_WIDTH
                : SUMMARY_VALUE_WIDTH,
          ...(index === 0 ? {} : { numberFormat: REVENUE_FORMAT }),
        })),
      },
      {
        id: MIX_SHEET,
        name: "Quarterly mix",
        rowCount: MIX_ROWS,
        columns: Array.from({ length: MIX_COLUMNS }, (_, index) => ({
          key: `c${index}`,
          header: "",
          width: MIX_COLUMN_WIDTH,
        })),
      },
    ],
  };
}

/** Revenue by month (rows) and region (columns), with totals. */
export function revenuePivot(orders: StoryOrders): PivotDefinition {
  const last_row = orders.rowCount + HEADER_ROWS - 1;

  return {
    id: PIVOT_ID,
    name: "Revenue by month and region",
    source: {
      range: {
        sheet: ORDERS_SHEET,
        start: { row: 0, col: 0 },
        end: { row: last_row, col: ORDER_COLUMNS.length - 1 },
      },
    },
    anchor: { row: 0, col: 0 },
    rows: [MONTH_FIELD],
    columns: [REGION_FIELD],
    // The value field's format, which the PivotChart's value axis shows, as Excel's does.
    values: [{ field: REVENUE_FIELD, aggregation: "SUM", numberFormat: REVENUE_FORMAT }],
  };
}

/**
 * Each channel's revenue by quarter, as a share of that channel's revenue:
 * the Date field grouped into years and quarters (Excel's Group Field), in
 * tabular form, with every region until the reader picks one in the Region
 * report filter.
 */
export function quarterlyMixPivot(orders: StoryOrders): PivotDefinition {
  const last_row = orders.rowCount + HEADER_ROWS - 1;

  return {
    id: MIX_PIVOT_ID,
    name: "Quarterly channel mix",
    source: {
      range: {
        sheet: ORDERS_SHEET,
        start: { row: 0, col: 0 },
        end: { row: last_row, col: ORDER_COLUMNS.length - 1 },
      },
    },
    anchor: { row: 0, col: 0 },
    groups: [
      { field: DATE_FIELD, name: "Year", dates: { by: "years" } },
      { field: DATE_FIELD, name: "Quarter", dates: { by: "quarters" } },
    ],
    rows: [PIVOT_GROUP_FIELD_BASE, PIVOT_GROUP_FIELD_BASE + 1],
    columns: [CHANNEL_FIELD],
    values: [
      {
        field: REVENUE_FIELD,
        aggregation: "SUM",
        name: "Share of revenue",
        showValuesAs: { calculation: "percentOfColumnTotal" },
      },
    ],
    filters: [{ field: REGION_FIELD, values: [...STORY_REGIONS] }],
    layout: "tabular",
  };
}

/**
 * A line PivotChart of the pivot, one series per region, placed right of the
 * pivot's output. As an Excel PivotChart, it plots the month items that the
 * pivot's filters keep and never its totals.
 */
export function revenueChart(result: PivotResultView): ChartDefinition {
  const { anchor } = result;

  return {
    id: CHART_ID,
    kind: "line",
    title: "Revenue by region",
    axes: { yTitle: "Revenue" },
    legend: "bottom",
    anchor: {
      row: anchor.row,
      col: anchor.col + result.cols,
      offsetX: CHART_GAP_PX,
      offsetY: 0,
      width: CHART_WIDTH,
      height: CHART_HEIGHT,
    },
    series: [],
    pivot: PIVOT_ID,
  };
}

/** A column PivotChart of the quarterly mix: one series per channel, on a percentage axis. */
export function mixChart(result: PivotResultView): ChartDefinition {
  return {
    id: MIX_CHART_ID,
    kind: "column",
    title: "Each channel's revenue by quarter",
    legend: "bottom",
    anchor: {
      row: result.anchor.row,
      col: result.anchor.col + result.cols,
      offsetX: CHART_GAP_PX,
      offsetY: 0,
      width: MIX_CHART_WIDTH,
      height: CHART_HEIGHT,
    },
    series: [],
    pivot: MIX_PIVOT_ID,
  };
}

/** The revenue cell of the first order in the dip region's price-change month. */
export function firstDipOrder(orders: StoryOrders): CellAddress {
  for (let index = 0; index < orders.rowCount; index++) {
    if (orders.region[index] === DIP_REGION && orders.month[index] === PRICE_CHANGE_MONTH) {
      return { sheet: ORDERS_SHEET, row: index + HEADER_ROWS, col: REVENUE_FIELD };
    }
  }

  throw new Error(`The story has no ${DIP_REGION} order in ${PRICE_CHANGE_MONTH}`);
}

export interface AnalysisScenario {
  readonly ready: Promise<void>;
  grid(): Grid | null;
  /** The cell the "edit an order" step points at. */
  dipOrder(): CellAddress | null;
  /** The pivot's cell for the dip region in its price-change month. */
  dipCell(): CellAddress | null;
  /** The pivot's revenue for the dip region in its price-change month, which the edit moves. */
  dipTotal(): number | null;
  dispose(): void;
}

/** The pivot's cell at a month row and region column, found by its labels, and its value. */
function pivot_cell(
  grid: Grid,
  month: number,
  region: string,
): { addr: CellAddress; value: number } | null {
  const result = grid.getPivotResult(SUMMARY_SHEET, PIVOT_ID);
  if (result?.status !== "ok") return null;
  const at = (row: number, col: number) => result.cells[row * result.cols + col];
  // Column labels and the value caption share the header rows: search them all.
  let col = -1;
  for (let c = result.labelCols; c < result.cols; c++) {
    for (let r = 0; r < result.headerRows; r++) if (at(r, c) === region) col = c;
  }
  let row = -1;
  for (let r = result.headerRows; r < result.rows; r++) {
    if (at(r, result.labelCols - 1) === month) row = r;
  }
  if (row < 0 || col < 0) return null;
  return {
    addr: { sheet: SUMMARY_SHEET, row: result.anchor.row + row, col: result.anchor.col + col },
    value: Number(at(row, col)),
  };
}

/** Throws with the transaction's first issue, so a broken setup is visible on the page. */
function require_applied(
  result: { status: string; issues?: ReadonlyArray<{ message: string }> },
  what: string,
) {
  if (result.status === "applied") return;

  throw new Error(`${what} failed: ${result.issues?.[0]?.message ?? result.status}`);
}

/**
 * A Region slicer and a Date timeline over the pivot, placed where they
 * cover no report cell: right of the chart, the timeline under the slicer,
 * on a wide host; stacked under the pivot's output on a narrow one.
 */
export function revenueSlicers(result: PivotResultView, hostWidth: number): SheetSlicer[] {
  const stacked = hostWidth < STACKED_WIDTH;
  const slicer_height = stacked ? STACKED_SLICER_HEIGHT : SLICER_HEIGHT;
  const timeline_height = stacked ? STACKED_TIMELINE_HEIGHT : TIMELINE_HEIGHT;
  const slicer_rows = Math.ceil(slicer_height / SUMMARY_ROW_PX) + 1;
  const slicer_anchor = stacked
    ? { row: result.anchor.row + result.rows + 1, col: result.anchor.col, offsetX: 0, offsetY: 0 }
    : {
        row: result.anchor.row,
        col: result.anchor.col + result.cols,
        offsetX: CHART_GAP_PX + CHART_WIDTH + CHART_TOOLS_ROOM_PX,
        offsetY: 0,
      };
  const timeline_anchor = { ...slicer_anchor, row: slicer_anchor.row + slicer_rows };
  return [
    {
      kind: "slicer",
      id: REGION_SLICER_ID,
      name: "Region",
      anchor: { ...slicer_anchor, width: SLICER_WIDTH, height: slicer_height },
      pivots: [PIVOT_ID],
      field: REGION_FIELD,
    },
    {
      kind: "timeline",
      id: DATE_TIMELINE_ID,
      name: "Date",
      anchor: { ...timeline_anchor, width: TIMELINE_WIDTH, height: timeline_height },
      pivots: [PIVOT_ID],
      field: DATE_FIELD,
      level: "quarters",
    },
  ];
}

/**
 * Mount the full shell with the orders, then place the pivot and the chart on
 * the summary sheet through the public Grid API, as a host would.
 */
export function createAnalysisScenario(host: HTMLElement): AnalysisScenario {
  let shell: SpreadsheetShell | null = null;
  let dip_order: CellAddress | null = null;
  const disposal = new AbortController();
  let stop_framing: (() => void) | undefined;

  const ready = (async () => {
    // Dynamic: chart code stays out of the first chunk.
    const [{ chartsAddon: charts_addon }] = await Promise.all([
      import("@sheetwrite/charts"),
      whenStylesReady(),
    ]);
    disposal.signal.throwIfAborted();

    const orders = buildStoryOrders();
    const workbook = analysisWorkbook(orders);
    // The Orders columns fill the grid; the Summary keeps its widths, so the
    // chart stays beside the pivot.
    const orders_sheet = workbook.sheets[0];
    if (orders_sheet) {
      fitColumnsToHost(orders_sheet.columns, host.clientWidth, orders_sheet.rowCount ?? 0);
    }
    shell = await createSpreadsheetShell(host, {
      // As every other showcase: compact on a phone, full on a desktop.
      ribbon: { mode: "auto" },
      grid: {
        workbook,
        data: ordersData(orders),
        theme: siteGridTheme(),
        config: {},
        // The chart reads the pivot as soon as it is placed, so the pivot
        // family loads first; charts draw through the optional package, and
        // the pivot's field list and tabs come with the pivots add-on.
        engine: { preload: ["pivot"], addons: [pivotsAddon(), charts_addon()] },
        signal: disposal.signal,
      },
    });
    const { grid } = shell;
    stop_framing = frameOnStart(grid, host);

    const pivot = revenuePivot(orders);
    require_applied(grid.setPivot(pivot, SUMMARY_SHEET), "The revenue pivot");
    const result = grid.getPivotResult(SUMMARY_SHEET, PIVOT_ID);
    if (result?.status !== "ok") {
      throw new Error(
        `The revenue pivot did not compute: ${result?.error ?? result?.status ?? "missing"}`,
      );
    }

    require_applied(grid.setChart(revenueChart(result), SUMMARY_SHEET), "The revenue chart");
    for (const slicer of revenueSlicers(result, host.clientWidth)) {
      require_applied(grid.setSlicer(slicer, SUMMARY_SHEET), `The ${slicer.name} ${slicer.kind}`);
    }
    require_applied(grid.setPivot(quarterlyMixPivot(orders), MIX_SHEET), "The quarterly mix");
    const mix = grid.getPivotResult(MIX_SHEET, MIX_PIVOT_ID);
    if (mix?.status !== "ok") {
      throw new Error(
        `The quarterly mix did not compute: ${mix?.error ?? mix?.status ?? "missing"}`,
      );
    }
    require_applied(grid.setChart(mixChart(mix), MIX_SHEET), "The quarterly mix chart");
    dip_order = firstDipOrder(orders);
    grid.setActiveSheet(SUMMARY_SHEET);
    // Start in the empty column between the pivot and the chart: a cell inside
    // the pivot would open its field list over the chart before the reader acts.
    grid.setSelection({
      kind: "cell",
      addr: { sheet: SUMMARY_SHEET, row: result.anchor.row, col: result.anchor.col + result.cols },
    });
  })();

  const stop_theme = observeSiteTheme(() => shell?.setTheme(siteGridTheme()));
  const dip = () =>
    shell ? pivot_cell(shell.grid, iso_serial(PRICE_CHANGE_MONTH), DIP_REGION) : null;

  return {
    ready,
    grid: () => shell?.grid ?? null,
    dipOrder: () => dip_order,
    dipCell: () => dip()?.addr ?? null,
    dipTotal: () => dip()?.value ?? null,
    dispose() {
      disposal.abort();
      stop_framing?.();
      stop_theme();
      shell?.destroy();
      shell = null;
    },
  };
}

/** The company the story is about, for the page's workbook title. */
export const ANALYSIS_WORKBOOK_TITLE = `${STORY_COMPANY} / Orders 2025–2026.xlsx`;
