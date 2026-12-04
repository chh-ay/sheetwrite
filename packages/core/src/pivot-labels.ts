// The number formats of pivot labels. Excel shows the labels of a row or
// column field in the number format of its source field, so a date field
// lists dates, not serial numbers, and a currency field lists amounts. Value
// cells take their value field's format instead (see `PivotValueField`).

import { numberFormatDateKind } from "./number-format-kind.js";
import { sourceFieldSpan } from "./panels/pivot-model.js";
import { PIVOT_GROUP_FIELD_BASE } from "./pivot-calculations.js";
import type { Column } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";
import type { PivotDefinition } from "./types/pivot.js";

/** The number format of each row and column field, in axis order; undefined is General. */
export interface PivotAxisFormats {
  readonly rows: readonly (string | undefined)[];
  readonly columns: readonly (string | undefined)[];
}

/** The own number format of a cell, without its column's; undefined when it has none. */
export type CellNumberFormat = (sheet: SheetId, row: number, col: number) => string | undefined;

/**
 * The sheet column of source field `field` of `pivot`, and the number format
 * of the field: that of its first data cell, else its sheet column's, the
 * precedence the grid paints with. Excel takes a pivot field's format from
 * its source the same way. Null when the source or its table is gone.
 */
function field_source(
  pivot: PivotDefinition,
  field: number,
  sheets: readonly Sheet[],
  own_format: CellNumberFormat,
): { column: Column | undefined; format: string | undefined } | null {
  const tables = sheets.flatMap((sheet) => sheet.tables ?? []);
  const span = sourceFieldSpan(pivot.source, field, tables);
  if (span === null) return null;

  const column = sheets.find((sheet) => sheet.id === span.sheet)?.columns[span.col];
  const format =
    own_format(span.sheet, span.startRow, span.col) ??
    column?.cellStyle?.numberFormat ??
    column?.numberFormat;
  return { column, format };
}

/**
 * Whether number field `field` of `pivot` holds dates: its sheet column is a
 * date column, or its number format (see {@link field_source}) shows a date.
 * The field list then puts it in Rows, as Excel does a date field. Text is
 * never a date, so callers ask only for fields the engine types as numbers.
 */
export function pivotFieldIsDate(
  pivot: PivotDefinition,
  field: number,
  sheets: readonly Sheet[],
  own_format: CellNumberFormat,
): boolean {
  const source = field_source(pivot, field, sheets, own_format);
  return source?.column?.type === "date" || numberFormatDateKind(source?.format) === "date";
}

/**
 * The source number format of each row and column field of `pivot`. Null
 * when every axis field is General, so callers skip the labels.
 */
export function pivotAxisFormats(
  pivot: PivotDefinition,
  sheets: readonly Sheet[],
  own_format: CellNumberFormat,
): PivotAxisFormats | null {
  // A grouped field's items are text ("Jan", "0-9"), so its labels keep General.
  const format_of = (field: number) =>
    field >= PIVOT_GROUP_FIELD_BASE
      ? undefined
      : field_source(pivot, field, sheets, own_format)?.format;
  const rows = pivot.rows.map(format_of);
  const columns = pivot.columns.map(format_of);
  return rows.some(Boolean) || columns.some(Boolean) ? { rows, columns } : null;
}

/** Whether the labels of `pivot` need the engine's row depths: compact rows of several fields share one column. */
export function pivotNeedsRowDepths(pivot: PivotDefinition): boolean {
  return (pivot.layout ?? "compact") === "compact" && pivot.rows.length > 1;
}

/** Where a pivot output keeps its labels. */
export interface PivotLabelLayout {
  /** Rows above the first data row, `pageRows` included. */
  readonly headerRows: number;
  readonly labelCols: number;
  /** The report filter rows and the blank row below them. */
  readonly pageRows: number;
}

/**
 * The number format of output cell (`row`, `col`) of `pivot` when it is a
 * label, or undefined. As in Excel, report filter rows come first, then the
 * header's caption row ("Column Labels"), then column labels fill one header
 * row per column field. Outline and tabular rows have one label column per
 * row field; compact rows show every row field in one column, and
 * `row_depth` names the field of data row `n` (0 is the grand total), as
 * `pivotRowDepths` reports it. The captions are text, which no number
 * format changes.
 */
export function pivotLabelFormat(
  pivot: PivotDefinition,
  formats: PivotAxisFormats,
  layout: PivotLabelLayout,
  cell: readonly [row: number, col: number],
  row_depth: (row: number) => number | undefined,
): string | undefined {
  const [row, col] = cell;
  if (row < layout.headerRows) {
    const header_row = row - layout.pageRows;
    return col >= layout.labelCols && header_row > 0 ? formats.columns[header_row - 1] : undefined;
  }
  if (col >= layout.labelCols) return undefined;
  if ((pivot.layout ?? "compact") !== "compact") return formats.rows[col];
  if (pivot.rows.length === 1) return formats.rows[0];

  const depth = row_depth(row - layout.headerRows) ?? 0;
  return depth > 0 ? formats.rows[depth - 1] : undefined;
}
