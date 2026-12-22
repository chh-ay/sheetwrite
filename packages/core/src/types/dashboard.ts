import type { CellScalar } from "./cell.js";
import type { ChartView } from "./chart.js";
import type { SheetId } from "./coordinates.js";
import type { TableColumnRef } from "./data-model.js";
import type { PivotAxisLine } from "./pivot.js";

/** The kind of a sheet: cells, or a dashboard of items. Absent means `"worksheet"`. */
export type SheetKind = "worksheet" | "dashboard";

/**
 * Position and size of a dashboard item in grid units. The grid has 12
 * columns; rows grow downward. Items do not overlap.
 */
export interface DashboardBox {
  /** First column, 0-based; `x + w` is at most 12. */
  x: number;
  /** First row, 0-based. */
  y: number;
  /** Width in columns, 1 to 12. */
  w: number;
  /** Height in rows, 1 to 64. */
  h: number;
}

/** A pivot of the dashboard sheet, shown in a box. */
export interface DashboardPivotItem {
  /** Stable ID, unique on the dashboard. */
  id: string;
  /** Where the item sits on the dashboard grid, and its size. */
  box: DashboardBox;
  /** Tags the item as a pivot in `DashboardItem`. */
  kind: "pivot";
  /** `PivotDefinition.id` of a pivot on the same dashboard sheet. */
  pivot: string;
}

/**
 * A slicer: the distinct values of one table column, of which `selected`
 * pass. Every slicer of a dashboard filters every item that reads its table
 * through relationships.
 */
export interface DashboardSlicerItem {
  /** Stable ID, unique on the dashboard. */
  id: string;
  /** Where the item sits on the dashboard grid, and its size. */
  box: DashboardBox;
  /** Tags the item as a slicer in `DashboardItem`. */
  kind: "slicer";
  /** The table column whose values the slicer lists. */
  field: TableColumnRef;
  /** Values that pass; absent means every value passes. */
  selected?: CellScalar[];
  /** Caption; absent shows the column name. */
  title?: string;
  /**
   * How the slicer shows values that no row has under the other slicers. The
   * options follow Excel's slicer settings: `"dim"` (Visually indicate items
   * with no data, the default), `"hide"` (Hide items with no data) or `"show"`
   * (neither).
   */
  itemsWithNoData?: "dim" | "hide" | "show";
}

/** A chart of the dashboard sheet over one of its pivots, shown in a box. */
export interface DashboardChartItem {
  /** Stable ID, unique on the dashboard. */
  id: string;
  /** Where the item sits on the dashboard grid, and its size. */
  box: DashboardBox;
  /** Tags the item as a chart in `DashboardItem`. */
  kind: "chart";
  /** `ChartDefinition.id` of a chart on the same dashboard sheet; its `pivot` names the data. */
  chart: string;
}

/**
 * A KPI card: the value of one data model measure, in the filter context of
 * the dashboard's slicers, shown large in a box.
 */
export interface DashboardKpiItem {
  /** Stable ID, unique on the dashboard. */
  id: string;
  /** Where the item sits on the dashboard grid, and its size. */
  box: DashboardBox;
  /** Tags the item as a KPI card in `DashboardItem`. */
  kind: "kpi";
  /** `Measure.id` of a measure of the workbook's data model. */
  measure: string;
  /** Caption; absent shows the measure name. */
  title?: string;
  /** Excel number-format code of the value; absent shows it as General. */
  numberFormat?: string;
}

/** One item of a dashboard. */
export type DashboardItem =
  | DashboardPivotItem
  | DashboardSlicerItem
  | DashboardChartItem
  | DashboardKpiItem;

/** The layout of a dashboard sheet. */
export interface Dashboard {
  /** Items in reading order: by `box.y`, then by `box.x`. */
  items: DashboardItem[];
}

/**
 * The static content of one dashboard item for an XLSX export. Core computes
 * it; Excel has no dashboard sheet, so the export writes these values.
 */
export interface DashboardItemExport {
  /** `DashboardItem.id` of the item this content fills. */
  readonly id: string;
  /** Rows of values from the top-left corner of the box; the first row is the caption. */
  readonly cells: readonly (readonly CellScalar[])[];
  /** Excel number format of each cell in `cells`, in the same shape; null shows it as General. */
  readonly numberFormats: readonly (readonly (string | null)[])[];
  /**
   * For a pivot's output: the rows at the top above its first value row
   * (report filters, the blank row below them, and column labels).
   */
  readonly headerRows?: number;
  /** For a pivot's output: the columns at the left that hold row labels. */
  readonly labelCols?: number;
  /** For a pivot's output: the columns below its report filter rows, which can be wider. */
  readonly reportCols?: number;
  /** For the output of a worksheet pivot that a chart shows: its rows below the headers. */
  readonly rowLines?: readonly PivotAxisLine[];
  /** For the output of a worksheet pivot that a chart shows: its columns right of the labels. */
  readonly columnLines?: readonly PivotAxisLine[];
  /** A chart item's resolved view; the export writes it as a chart with literal data. */
  readonly chart?: ChartView;
}

/** The static content of the items of one dashboard sheet. */
export interface DashboardExport {
  /** Stable ID of the dashboard sheet. */
  readonly sheet: SheetId;
  /** The content of each item, in the dashboard's item order. */
  readonly items: readonly DashboardItemExport[];
}
