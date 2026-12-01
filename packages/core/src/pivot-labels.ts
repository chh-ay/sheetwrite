// The number formats of pivot labels. Excel shows the labels of a row or
// column field in the number format of its source field, so a date field
// lists dates, not serial numbers, and a currency field lists amounts. Value
// cells take their value field's format instead (see `PivotValueField`).

import { sourceDataRange } from "./panels/pivot-model.js";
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
 * The number format of source field `field` of `pivot`: the format of its
 * first data cell, else its sheet column's, the precedence the grid paints
 * with. Excel takes a pivot field's format from its source the same way.
 */
function field_format(
  pivot: PivotDefinition,
  field: number,
  sheets: readonly Sheet[],
  own_format: CellNumberFormat,
): string | undefined {
  const { source } = pivot;
  if (source.invalid) return undefined;

  const tables = sheets.flatMap((sheet) => sheet.tables ?? []);
  let col: number;
  let data = sourceDataRange(source, tables);
  if ("model" in source) {
    const ref = source.model.fields[field];
    const table = tables.find((candidate) => candidate.id === ref?.table);
    const offset = table?.columns.findIndex((column) => column.id === ref?.column) ?? -1;
    if (table === undefined || offset < 0) return undefined;
    data = sourceDataRange({ table: table.id }, tables);
    col = table.range.start.col + offset;
  } else {
    col = (data?.start.col ?? 0) + field;
  }
  if (data === null) return undefined;

  const column = sheets.find((sheet) => sheet.id === data.sheet)?.columns[col];
  return (
    own_format(data.sheet, data.start.row, col) ??
    column?.cellStyle?.numberFormat ??
    column?.numberFormat
  );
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
  const format_of = (field: number) => field_format(pivot, field, sheets, own_format);
  const rows = pivot.rows.map(format_of);
  const columns = pivot.columns.map(format_of);
  return rows.some(Boolean) || columns.some(Boolean) ? { rows, columns } : null;
}

/** Whether the labels of `pivot` need the engine's row depths: compact rows of several fields share one column. */
export function pivotNeedsRowDepths(pivot: PivotDefinition): boolean {
  return pivot.layout !== "tabular" && pivot.rows.length > 1;
}

/** Where a pivot output keeps its labels. */
export interface PivotLabelLayout {
  readonly headerRows: number;
  readonly labelCols: number;
}

/**
 * The number format of output cell (`row`, `col`) of `pivot` when it is a
 * label, or undefined. As in Excel, the first header row holds the captions
 * ("Column Labels"), then column labels fill one header row per column
 * field. Tabular rows have one label column per row field; compact rows show
 * every row field in one column, and `row_depth` names the field of data row
 * `n` (0 is the grand total), as `pivotRowDepths` reports it. The captions
 * are text, which no number format changes.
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
    return col >= layout.labelCols && row > 0 ? formats.columns[row - 1] : undefined;
  }
  if (col >= layout.labelCols) return undefined;
  if (pivot.layout === "tabular") return formats.rows[col];
  if (pivot.rows.length === 1) return formats.rows[0];

  const depth = row_depth(row - layout.headerRows) ?? 0;
  return depth > 0 ? formats.rows[depth - 1] : undefined;
}
