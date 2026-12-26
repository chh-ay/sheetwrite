// Pivot-table definition, field-list and result-view contracts.
// No runtime values live here.

import type { CellScalar } from "./cell.js";
import type { CellAddress, Range } from "./coordinates.js";
import type { TableColumnRef } from "./data-model.js";
import type { WorkbookTableId } from "./table.js";

/**
 * Aggregation applied to one value field, as Excel's Summarize Values By
 * offers it. `COUNT` is Excel's Count Numbers and `COUNTA` its Count;
 * `STDEV`/`VAR` are the sample forms and `STDEVP`/`VARP` the population
 * forms. Semantics match the worksheet functions of the same names.
 */
export type PivotAggregation =
  | "SUM"
  | "COUNT"
  | "AVERAGE"
  | "MIN"
  | "MAX"
  | "COUNTA"
  | "DISTINCTCOUNT"
  | "PRODUCT"
  | "STDEV"
  | "STDEVP"
  | "VAR"
  | "VARP";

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
 * Excel's Show Values As calculations (Value Field Settings › Show Values
 * As). Each shows a value cell against other cells of the same value field:
 * a share of a total, a difference from a base item, a running total, a
 * rank, or Excel's Index.
 */
export type PivotShowValuesAs =
  | "percentOfGrandTotal"
  | "percentOfColumnTotal"
  | "percentOfRowTotal"
  | "percentOf"
  | "percentOfParentRowTotal"
  | "percentOfParentColumnTotal"
  | "percentOfParentTotal"
  | "differenceFrom"
  | "percentDifferenceFrom"
  | "runningTotalIn"
  | "percentRunningTotalIn"
  | "rankSmallestToLargest"
  | "rankLargestToSmallest"
  | "index";

/**
 * A value field's Show Values As calculation. `baseField` (a source or
 * grouped field) is needed by percentOf, differenceFrom,
 * percentDifferenceFrom, percentOfParentTotal, runningTotalIn,
 * percentRunningTotalIn and the ranks; a base field on neither axis shows
 * `#N/A`, as in Excel. `baseItem` is needed by percentOf, differenceFrom and
 * percentDifferenceFrom: an item of the base field as the pivot shows it,
 * or Excel's (previous) and (next).
 */
export interface PivotShowValues {
  calculation: PivotShowValuesAs;
  baseField?: number;
  baseItem?: { item: CellScalar } | "previous" | "next";
}

/**
 * One implicit aggregation or saved measure; `name` overrides its caption.
 * `numberFormat` is the Excel number-format code of its value cells, as
 * Excel's Value Field Settings › Number Format sets it; absent shows them as
 * General, as Excel does for a new value field. `field` may name a
 * calculated field (`PIVOT_CALCULATED_FIELD_BASE + c`), which always sums.
 * `showValuesAs` absent is No Calculation.
 */
export type PivotValueField =
  | {
      field: number;
      aggregation: PivotAggregation;
      name?: string;
      numberFormat?: string;
      showValuesAs?: PivotShowValues;
    }
  | { measure: string; name?: string; numberFormat?: string };

/** The date and time parts of Excel's Grouping dialog. */
export type PivotDateGroupBy =
  | "years"
  | "quarters"
  | "months"
  | "days"
  | "hours"
  | "minutes"
  | "seconds";

/**
 * One grouped field, as Excel's Group Field and Group Selection make it.
 * Grouped field `g` is field `PIVOT_GROUP_FIELD_BASE + g` in `rows`,
 * `columns`, the filters, the sorts and `baseField`. `field` is the source
 * field it groups; `name` replaces the default caption ("Months (Date)",
 * the field's own name for number ranges, "Region2" for a Group Selection).
 *
 * - `dates`: one part per grouped field; `days` above 1 groups runs of that
 *   many days from `start`. `start` and `end` are date serials; absent is
 *   Excel's Auto, the field's first or last date. Dates outside them fall in
 *   `<start` and `>end` items.
 * - `numbers`: ranges `by` wide from `start` to `end` (absent: the field's
 *   smallest and largest number).
 * - `items`: each named group holds the listed items; other items stay
 *   themselves.
 */
export type PivotFieldGroup = { field: number; name?: string } & (
  | { dates: { by: PivotDateGroupBy; days?: number; start?: number; end?: number } }
  | { numbers: { by: number; start?: number; end?: number } }
  | { items: { name: string; items: CellScalar[] }[] }
);

/**
 * A calculated field: a pivot formula over other fields, evaluated on their
 * sums in each cell, totals included, as Excel does. Names a source field by
 * its name, quoted (`'Unit Price'`) when it is not one word.
 */
export interface PivotCalculatedField {
  name: string;
  formula: string;
}

/**
 * Some items of a field: `only` the listed ones, or `allBut` them. `allBut`
 * also takes items that come later, as Excel's "Include new items in manual
 * filter" does; `only` leaves them out.
 */
export type PivotItemChoice =
  /** At least one item. */
  { only: CellScalar[]; allBut?: never } | { allBut: CellScalar[]; only?: never };

/**
 * The item filter of one source field: source rows with an item that isn't
 * chosen don't count. Without `only` or `allBut` it is Excel's "(All)": the
 * field stands in the Filters area and every row counts, whatever comes later.
 */
export type PivotFilter = {
  /** Zero-based index of the source field to filter on. */
  field: number;
} & (PivotItemChoice | { only?: never; allBut?: never });

/**
 * Excel's Date Filters › Between, which a timeline sets: only source rows
 * whose `field` holds a date on a day from `start` through `end` contribute,
 * whatever their time of day. Text, blank and error values never pass.
 */
export interface PivotDateFilter {
  /** Zero-based index of the source field to filter on; not a grouped field. */
  field: number;
  /** Date serial of the first day kept, a whole number. */
  start: number;
  /** Date serial of the last day kept, a whole number no less than `start`. */
  end: number;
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
 * outer item and keeps `count` of them and any item tied with the last, or
 * those that reach `count` percent of their total, or a running sum of
 * `count`. A filter on a field that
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

/**
 * Sort of one axis field: by its labels, or with `byValue` by the
 * aggregate of value field `byValue.value` (an index into `values`) in the
 * Grand Total, or in the item of the other axis that `byValue.column`
 * names, outer item first. Fields without a sort key sort ascending.
 */
export interface PivotSort {
  /** Whether the field is on the row or the column axis. */
  axis: "rows" | "columns";
  /** Index of the field whose items are sorted. */
  field: number;
  /** `true` sorts Z to A, or largest to smallest by value. */
  descending: boolean;
  byValue?: { value: number; column?: CellScalar[] };
}

/**
 * How row labels lay out (Excel's Report Layout): compact form indents each
 * inner field in the column of the one before it; outline form gives each
 * field its own column and each item its own row; tabular form gives each
 * field its own column and starts an item on its first child's row.
 */
export type PivotLayout = "compact" | "outline" | "tabular";

/**
 * Excel's Field Settings for one row, column or filter field. Absent keys
 * take the pivot-wide setting: `layout`, `subtotals`, `repeatLabels` and
 * `blankRows` of the definition.
 */
export interface PivotFieldSettings {
  /** Zero-based index of the source field. */
  field: number;
  /** Custom Name: the field's caption in headers and report filter rows. */
  name?: string;
  /** Subtotals › Automatic (`"automatic"`) or None (`"none"`). */
  subtotals?: "automatic" | "none";
  /** Layout & Print › Show item labels in compact, outline or tabular form. */
  layout?: PivotLayout;
  /** "Display subtotals at the top of each group"; tabular form always shows them at the bottom. */
  subtotalsAtTop?: boolean;
  /** "Repeat item labels" (outline and tabular form). */
  repeatLabels?: boolean;
  /** "Insert blank line after each item label". */
  blankRowAfter?: boolean;
  /** "Insert page break after each item": kept and saved; no effect on screen. */
  pageBreakAfter?: boolean;
  /**
   * Excel's manual item order: the items in this order, ahead of those the
   * list leaves out, which follow in label order. Typing an item's name over
   * another item's label moves it there. A `sort` entry of the field
   * replaces it, as sorting does in Excel.
   */
  itemOrder?: CellScalar[];
}

/** A custom caption for one item of a field, as typing over an item label sets it. */
export interface PivotItemName {
  /** Zero-based index of the source field. */
  field: number;
  /** The item, compared as keys group: blank, `FALSE`, 0 and "" are one item, text without case. */
  item: CellScalar;
  /** The caption shown instead of the item's value; unique within the field without case. */
  name: string;
}

/**
 * The collapsed items of one row or column field (Excel's - buttons and
 * Expand/Collapse): a collapsed item shows one row (or column) with its
 * totals and hides its inner items.
 */
export interface PivotCollapsed {
  /** Zero-based index of a row or column field that is not the innermost of its axis. */
  field: number;
  /** The collapsed items; with `all`, the items left expanded. */
  items?: CellScalar[];
  /** Collapse Entire Field: every item but `items`. */
  all?: true;
}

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
  /** Date ranges that limit which source rows contribute; at most one per field. */
  dateFilters?: PivotDateFilter[];
  /** Value Filters of row and column fields; at most one per field. */
  valueFilters?: PivotValueFilter[];
  /** Label order of grouped fields; each key names a field that groups its axis. */
  sort?: PivotSort[];
  /** Grouped fields; see {@link PivotFieldGroup}. */
  groups?: PivotFieldGroup[];
  /** Calculated fields, which value fields name by `PIVOT_CALCULATED_FIELD_BASE + c`. */
  calculatedFields?: PivotCalculatedField[];
  /** PivotTable style and Style Options. Default: `PivotStyleLight16` with Excel's default options. */
  style?: PivotStyle;
  /**
   * Grand-total row at the bottom (PIVOTBY `row_total_depth`; Excel's
   * grand totals "for columns", which it writes as OOXML `rowGrandTotals`).
   * Default `true`.
   */
  rowTotals?: boolean;
  /**
   * Grand-total column at the right (PIVOTBY `col_total_depth`; Excel's
   * grand totals "for rows", which it writes as OOXML `colGrandTotals`).
   * Default `true`.
   */
  columnTotals?: boolean;
  /**
   * Subtotals of each outer item on a multi-field axis (Design › Subtotals):
   * `false` hides them; `"top"` shows them in the item's own row and
   * `"bottom"` after its items, as "<item> Total". `true` is Excel's default:
   * at the top in compact and outline form, at the bottom in tabular form,
   * which always shows them at the bottom. Default `true`.
   */
  subtotals?: boolean | "top" | "bottom";
  /** Report Layout of every field. Default `"compact"`. */
  layout?: PivotLayout;
  /** Report Layout › Repeat All Item Labels (outline and tabular form). Default `false`. */
  repeatLabels?: boolean;
  /** Blank Rows › Insert Blank Line after Each Item. Default `false`. */
  blankRows?: boolean;
  /**
   * Field Settings of single fields; at most one per field. Each key that
   * an entry sets wins over the pivot-wide setting.
   */
  fields?: PivotFieldSettings[];
  /**
   * Σ Values in the Rows area: each value field gets its own row under each
   * item instead of its own column. Applies with two or more value fields,
   * as Excel shows Σ Values only then. Default `false`.
   */
  valuesOnRows?: boolean;
  /**
   * Σ Values' position among the fields of its axis: 0 is outermost.
   * Default: innermost.
   */
  valuesPosition?: number;
  /**
   * PivotTable Options › "When in compact form indent row labels": the
   * characters each compact level indents its labels, 0 to 127. Default 1.
   */
  compactIndent?: number;
  /** Analyze › Field Headers: the "Row Labels", "Column Labels" and field captions. Default `true`. */
  showFieldHeaders?: boolean;
  /** PivotTable Options › "For empty cells show": the text of value cells with no data. Default: blank. */
  emptyCellText?: string;
  /** PivotTable Options › "For error values show": the text that replaces error values. Default: the error. */
  errorText?: string;
  /** The caption that replaces "Row Labels" (OOXML `rowHeaderCaption`). */
  rowHeaderCaption?: string;
  /** The caption that replaces "Column Labels" (OOXML `colHeaderCaption`). */
  columnHeaderCaption?: string;
  /** Custom captions of items; at most one per field and item. */
  itemNames?: PivotItemName[];
  /** Collapsed items of row and column fields; at most one entry per field. */
  collapsed?: PivotCollapsed[];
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
   * PivotTable Analyze › Show › +/- Buttons (OOXML `showDrill`): the buttons
   * beside the labels of items whose field has inner fields, which expand
   * and collapse them. Default `true`.
   */
  showExpandButtons?: boolean;
  /**
   * Output cells a file saved for this pivot, row-major from `anchor`: for
   * example the cells Excel rendered. At most 1,000,000 cells, and
   * `cells.length` is `rows * cols`.
   *
   * - No engine shows these values: the engine computes the output from the
   *   definition once its pivot family loads.
   * - `setPivot` on the Grid or store removes them, because the saved
   *   values no longer match a changed definition. A row or column edit
   *   keeps them only when the output rectangle moves without a change;
   *   an edit inside the rectangle removes them.
   * - Snapshots, sync and XLSX export keep them, so a file round trip
   *   returns them unchanged.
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
  /**
   * For a field of numbers, the date parts Excel's automatic grouping adds
   * when it is a date field put on Rows or Columns: years, quarters and
   * months for dates in two or more years, months and days for dates in two
   * or more months of one year, none for one month. Empty otherwise.
   */
  automaticDateGroups: PivotDateGroupBy[];
}

/** One data row or value column of a pivot's output. */
export interface PivotAxisLine {
  /**
   * - `item`: an item's own line; a group's heading too.
   * - `total`: a subtotal, or a grand total when `items` is empty.
   * - `blank`: the blank line after an item.
   */
  readonly kind: "item" | "total" | "blank";
  /** The items of the axis's fields, outermost first, down to the line's own. */
  readonly items: readonly CellScalar[];
  /** The value field the line names, an index into `PivotDefinition.values`; null for none. */
  readonly value: number | null;
}

/**
 * Plain-JSON view of one pivot's output, for the field list and other UI.
 *
 * - `ok`: the output occupies `rows` x `cols` cells from `anchor`; `cells`
 *   holds their values row-major. The first `headerRows` rows hold the
 *   report filter rows (`pageRows` of them, the blank row below them
 *   included) and the column labels; the first `labelCols` columns hold
 *   row labels.
 * - `error`: the anchor shows `error` (for example `#SPILL!` or `#REF!`)
 *   and `cells` is empty.
 * - `unavailable`: the engine's pivot family has not loaded yet, so the
 *   output is not computed; `cells` is empty. The definition is still kept,
 *   saved and synchronized, and the pivot computes when the family arrives.
 */
export interface PivotResultView {
  /** Whether the output was computed, failed, or is not computed yet. */
  status: "ok" | "error" | "unavailable";
  /** The error the anchor shows, such as `#SPILL!`; only when `status` is `error`. */
  error?: string;
  /** Top-left cell of the output. */
  anchor: CellAddress;
  /** Number of rows the output takes. */
  rows: number;
  /** Number of columns the output takes. */
  cols: number;
  /** Number of rows at the top above the first data row: report filters and column labels. */
  headerRows: number;
  /** Number of rows at the top that hold report filters, and the blank row below them; 0 without. */
  pageRows: number;
  /** Number of columns at the left that hold row labels. */
  labelCols: number;
  /**
   * Number of columns of the report below the report filter rows. `cols` is
   * larger when those rows are wider, as above a single value.
   */
  reportCols: number;
  /** The output values, row by row. */
  cells: CellScalar[];
}
