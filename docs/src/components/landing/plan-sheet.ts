/*
 * The hero's workbook: a small sales plan. The page's first paint draws it as
 * a table (HeroSheet.tsx) and the engine then runs the same cells
 * (hero-sheet-live.ts), so both read their data and geometry from here.
 */

/** Each region's units and unit price; revenue is their product. */
export const PLAN_REGIONS = [
  ["North", 128, 42],
  ["West", 140, 48],
  ["South", 112, 44],
  ["East", 104, 46],
] as const;

export const PLAN_HEADERS = ["Region", "Units", "Price", "Revenue"] as const;
export const PLAN_TOTAL_LABEL = "Total";
export const PLAN_CHART_TITLE = "Revenue by region";

/** The sheet's rows, the header row included: more than its window shows, as a workbook has. */
export const PLAN_ROWS = 20;
/** The rows the sheet's window shows, the cut last one included. */
export const PLAN_WINDOW_ROWS = 9;
/** The chart covers the rows beside the table, in rows. */
export const PLAN_CHART_ROWS = 8;
/** The selected cell when the sheet opens: West's units, the number to change. */
export const PLAN_SELECTED = { row: 2, col: 1, name: "B3" } as const;

/** Sizes in CSS pixels; the page's rows are the sheet's rows. */
export const PLAN_ROW_PX = 32;
export const PLAN_ROW_HEADER_PX = 40;
export const PLAN_COLUMN_PX = 72;
/** The space between the table and the chart. */
export const PLAN_CHART_GAP_PX = 16;
/**
 * A sheet's far edge fades while columns stay hidden past it, and the grid
 * adds empty columns past the plan's own. The table and the chart keep clear
 * of the fade, so it lies over empty cells only.
 */
export const PLAN_EDGE_FADE_PX = 44;
/** The chart is left out where it would be narrower than this. */
export const PLAN_MIN_CHART_PX = 180;
/** The grid's own width for the empty columns it adds past the plan's. */
export const PLAN_EMPTY_COLUMN_PX = 100;

/** The width of a data column in a sheet `host_width` wide: the plan's, or less on a narrow one. */
export function planColumnWidth(host_width: number): number {
  const shared = Math.floor((host_width - PLAN_ROW_HEADER_PX - PLAN_EDGE_FADE_PX) / 4);
  return Math.min(PLAN_COLUMN_PX, shared);
}

/** The chart's width beside the table in a sheet `host_width` wide. */
export function planChartWidth(host_width: number): number {
  return (
    host_width -
    PLAN_ROW_HEADER_PX -
    4 * planColumnWidth(host_width) -
    PLAN_CHART_GAP_PX -
    PLAN_EDGE_FADE_PX
  );
}

export interface PlanTotals {
  readonly revenues: readonly number[];
  readonly units: number;
  readonly revenue: number;
}

/** What the sheet's formulas return for the starting numbers. */
export function planTotals(): PlanTotals {
  const revenues = PLAN_REGIONS.map(([, units, price]) => units * price);
  return {
    revenues,
    units: PLAN_REGIONS.reduce((sum, [, units]) => sum + units, 0),
    revenue: revenues.reduce((sum, revenue) => sum + revenue, 0),
  };
}

/** A whole-dollar amount as the sheet's `$#,##0` format shows it. */
export function planCurrency(amount: number): string {
  return `$${amount.toLocaleString("en")}`;
}
