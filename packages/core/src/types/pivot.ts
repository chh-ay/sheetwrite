// Pivot-table definition, field-list and result-view contracts.
// No runtime values live here.

import type { CellScalar } from "./cell.js";
import type { CellAddress, Range } from "./coordinates.js";
import type { TableColumnRef } from "./data-model.js";
import type { WorkbookTableId } from "./table.js";

/** Aggregation applied to one value field. Semantics match PIVOTBY's aggregations. */
export type PivotAggregation =
  | "SUM"
  | "COUNT"
  | "AVERAGE"
  | "MIN"
  | "MAX"
  | "COUNTA"
  | "DISTINCTCOUNT";

/**
 * Data a pivot summarizes.
 *
 * - A range source includes its header row: the first range row names the
 *   fields, and field `i` is the column `range.start.col + i`.
 * - A table source names a workbook table by its stable `WorkbookTable.id`.
 *   Field `i` is table column `i`; header and totals rows are excluded.
 * - A model source has one base table (the many side). Field `i` names
 *   `model.fields[i]` by stable table and column IDs. Other tables must be
 *   reachable from the base by following many-to-one relationships.
 *
 * When the source disappears (its sheet, its table, or every source row or
 * column is deleted), core sets `invalid: true` and keeps the reference
 * unchanged. The engine then shows `#REF!` at the anchor.
 */
export type PivotSource =
  | { range: Range; invalid?: true }
  | { table: WorkbookTableId; invalid?: true }
  | { model: { table: WorkbookTableId; fields: TableColumnRef[] }; invalid?: true };

/**
 * One implicit aggregation or saved measure; `name` overrides its caption.
 * `numberFormat` is the Excel number-format code of its value cells, as
 * Excel's Value Field Settings › Number Format sets it; absent shows them as
 * General, as Excel does for a new value field.
 */
export type PivotValueField =
  | { field: number; aggregation: PivotAggregation; name?: string; numberFormat?: string }
  | { measure: string; name?: string; numberFormat?: string };

/** Keep-list filter: only source rows whose `field` value is in `values` contribute. */
export interface PivotFilter {
  /** Zero-based index of the source field to filter on. */
  field: number;
  /** The values to keep; source rows with any other value are left out. */
  values: CellScalar[];
}

/**
 * A Label Filters condition, as Excel's PivotTable dropdown offers it: equal,
 * begins with, ends with or contains (each also negated), an order
 * comparison, or between two values, ends included.
 */
export type PivotLabelOp =
  | "eq"
  | "neq"
  | "beginsWith"
  | "notBeginsWith"
  | "endsWith"
  | "notEndsWith"
  | "contains"
  | "notContains"
  | "gt"
  | "gte"
  | "lt"
  | "lte"
  | "between"
  | "notBetween";

/**
 * Excel's Label Filters on one row or column field: only items whose caption
 * passes show. Text conditions compare without case and read `*` and `?` as
 * wildcards (`~` escapes them); order conditions compare as the field sorts
 * its items. A blank item's caption is `(blank)`. A filter on a field that
 * groups neither axis does nothing.
 */
export interface PivotLabelFilter {
  /** Zero-based index of the source field whose items are filtered. */
  field: number;
  op: PivotLabelOp;
  /** The text or number the caption is compared with; the lower end of a range. */
  value: string | number;
  /** The upper end of `between` and `notBetween`. */
  to?: string | number;
}

/** A Value Filters comparison: equal, an order comparison, or between two numbers, ends included. */
export type PivotValueOp = "eq" | "neq" | "gt" | "gte" | "lt" | "lte" | "between" | "notBetween";

/**
 * Excel's Value Filters on one row or column field: only items whose
 * aggregate of value field `valueField` (an index into `values`) passes show,
 * and totals count only the items shown. An item's aggregate is its total
 * over the other axis. Top 10 ranks an item among the items under the same
 * outer item and keeps `count` of them, or those that reach `count` percent
 * of their total, or a running sum of `count`. A filter on a field that
 * groups neither axis, or on a measure or a missing value field, does
 * nothing.
 */
export type PivotValueFilter =
  | {
      field: number;
      valueField: number;
      op: PivotValueOp;
      value: number;
      /** The upper end of `between` and `notBetween`. */
      to?: number;
    }
  | {
      field: number;
      valueField: number;
      /** Top 10: the largest or the smallest items. */
      top: "top" | "bottom";
      count: number;
      by: "items" | "percent" | "sum";
    };

/** Sort of one axis field by its labels. Fields without a sort key sort ascending. */
export interface PivotSort {
  /** Whether the field is on the row or the column axis. */
  axis: "rows" | "columns";
  /** Zero-based index of the source field whose labels are sorted. */
  field: number;
  /** `true` sorts Z to A; `false` sorts A to Z. */
  descending: boolean;
}

/** Layout of row labels: one indented label column, or one label column per row field. */
export type PivotLayout = "compact" | "tabular";

/**
 * A pivot's PivotTable style and its PivotTable Style Options, as Excel's
 * PivotTable Design tab sets them (OOXML `pivotTableStyleInfo`). Absent
 * options take Excel's defaults: row and column headers on, bands off.
 */
export interface PivotStyle {
  /**
   * The style's name, such as `PivotStyleLight16`, Excel's default. A name
   * from a file is kept and saved again; the grid draws every name in the
   * default style's look. Absent is Excel's None: the pivot draws plain.
   */
  name?: string;
  /** Special formatting for the row labels: bold subtotal rows. Default `true`. */
  rowHeaders?: boolean;
  /** Special formatting for the header rows: the accent fill and bold. Default `true`. */
  columnHeaders?: boolean;
  /** Every other data row tinted. Default `false`. */
  bandedRows?: boolean;
  /** Every other value column tinted. Default `false`. */
  bandedColumns?: boolean;
}

/**
 * Serializable pivot-table definition, owned by the sheet that holds its
 * anchor. The output starts at `anchor` and spills right and down.
 */
export interface PivotDefinition {
  /** Stable identity, unique in the workbook. */
  id: string;
  /** User-facing caption. */
  name: string;
  /** Data the pivot summarizes. */
  source: PivotSource;
  /**
   * Top-left output cell on the owning sheet. Deleting the anchor's row or
   * column keeps the pivot and moves the anchor to the first surviving cell
   * at the deletion position.
   */
  anchor: { row: number; col: number };
  /** Source field indices that group the output rows, outermost first. */
  rows: number[];
  /** Source field indices that group the output columns, outermost first. */
  columns: number[];
  /** Aggregated fields, in output order. */
  values: PivotValueField[];
  /** Keep-lists that limit which source rows contribute; at most one per field. */
  filters?: PivotFilter[];
  /** Label Filters of row and column fields; at most one per field. */
  labelFilters?: PivotLabelFilter[];
  /** Value Filters of row and column fields; at most one per field. */
  valueFilters?: PivotValueFilter[];
  /** Label order of grouped fields; each key names a field that groups its axis. */
  sort?: PivotSort[];
  /** PivotTable style and Style Options. Default: `PivotStyleLight16` with Excel's default options. */
  style?: PivotStyle;
  /**
   * Grand-total row at the bottom (PIVOTBY `row_total_depth`; OOXML
   * `colGrandTotals`). Default `true`.
   */
  rowTotals?: boolean;
  /**
   * Grand-total column at the right (PIVOTBY `col_total_depth`; OOXML
   * `rowGrandTotals`). Default `true`.
   */
  columnTotals?: boolean;
  /** Subtotal rows and columns for each outer group of a multi-field axis. Default `true`. */
  subtotals?: boolean;
  /** Default `"compact"`. */
  layout?: PivotLayout;
  /**
   * Excel's "Autofit column widths on update" (PivotTable Options; OOXML
   * `useAutoFormatting`): after a change to the pivot through the UI, or a
   * Refresh, its output columns fit their contents. Default `true`.
   */
  autofitColumns?: boolean;
  /**
   * Excel's "Preserve cell formatting on update" (PivotTable Options; OOXML
   * `preserveFormatting`). With `false`, a change to the pivot through the UI,
   * or a Refresh, clears the cell formatting of the cells its output covered.
   * Default `true`.
   */
  preserveFormatting?: boolean;
  /**
   * Excel's PivotTable Options › Data › Enable show details (OOXML
   * `enableDrill`): whether a double-click on a value, or Show Details,
   * lists the source rows behind it on a new sheet. Default `true`.
   */
  enableShowDetails?: boolean;
  /**
   * Output cells a file saved for this pivot, row-major from `anchor`: for
   * example the cells Excel rendered. At most 1,000,000 cells, and
   * `cells.length` is `rows * cols`.
   *
   * - The default engine computes no pivots, so it shows these values from
   *   the anchor. Formulas read them, and local writes into them are refused.
   *   A source cell, formula or spill in the rectangle shows `#SPILL!` at
   *   the anchor until it is cleared.
   * - The full engine ignores these values and recalculates the output.
   * - `setPivot` on the Grid or store removes them, because the saved
   *   values no longer match a changed definition. A row or column edit
   *   keeps them only when the output rectangle moves without a change;
   *   an edit inside the rectangle removes them.
   * - Snapshots, sync and XLSX export keep them on every engine.
   */
  savedOutput?: { rows: number; cols: number; cells: CellScalar[] };
}

/** Inferred type of one source field from its data rows. */
export type PivotFieldType = "number" | "text" | "boolean" | "mixed" | "blank";

/** One source field offered by the field list. */
export interface PivotSourceField {
  /** Source field index, as used by `rows`, `columns`, `values` and `filters`. */
  index: number;
  /** Field name, from the source header row or table column. */
  header: string;
  /** Type inferred from the field's data rows. */
  type: PivotFieldType;
}

/**
 * Plain-JSON view of one pivot's output, for the field list and other UI.
 *
 * - `ok`: the output occupies `rows` x `cols` cells from `anchor`; `cells`
 *   holds their values row-major. The first `headerRows` rows hold column
 *   labels and the first `labelCols` columns hold row labels.
 * - `error`: the anchor shows `error` (for example `#SPILL!` or `#REF!`)
 *   and `cells` is empty.
 * - `unavailable`: the loaded engine computes no pivots (the default
 *   engine) and the pivot has no saved output. The definition is still
 *   kept, saved and synchronized.
 * - `saved`: the default engine shows `savedOutput`, which a file saved;
 *   `cells` holds those values and `headerRows`/`labelCols` are 0.
 */
export interface PivotResultView {
  /** Whether the output was computed, failed, cannot be computed, or comes from the file. */
  status: "ok" | "error" | "unavailable" | "saved";
  /** The error the anchor shows, such as `#SPILL!`; only when `status` is `error`. */
  error?: string;
  /** Top-left cell of the output. */
  anchor: CellAddress;
  /** Number of rows the output takes. */
  rows: number;
  /** Number of columns the output takes. */
  cols: number;
  /** Number of rows at the top that hold column labels. */
  headerRows: number;
  /** Number of columns at the left that hold row labels. */
  labelCols: number;
  /** The output values, row by row. */
  cells: CellScalar[];
}
