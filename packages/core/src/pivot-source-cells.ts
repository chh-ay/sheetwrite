// The cells a pivot source reads. Every grid reads them to format the labels
// of pivot output (pivot-labels.ts), so they live apart from the field list's
// model (panels/pivot-model.ts), which the pivots add-on loads.

import type { ColumnSpan } from "./data-window-reads.js";
import type { Range } from "./types/coordinates.js";
import type { PivotSource } from "./types/pivot.js";
import type { WorkbookTable } from "./types/table.js";

/** The rectangle of data rows a source reads, without header and totals rows. */
export function sourceDataRange(
  source: PivotSource,
  tables: readonly WorkbookTable[],
): Range | null {
  if ("range" in source) {
    const { range } = source;
    if (range.end.row <= range.start.row) return null;
    return { ...range, start: { row: range.start.row + 1, col: range.start.col } };
  }

  const id = "model" in source ? source.model.table : source.table;
  const table = tables.find((candidate) => candidate.id === id);
  if (table === undefined) return null;
  const first = table.range.start.row + (table.headerRow ? 1 : 0);
  const last = table.range.end.row - (table.totalsRow ? 1 : 0);
  if (last < first) return null;
  return {
    ...table.range,
    start: { row: first, col: table.range.start.col },
    end: { row: last, col: table.range.end.col },
  };
}

/**
 * The data cells of source field `field`, top to bottom; null when the
 * source or its table is gone. A model field is a column of its own table.
 */
export function sourceFieldSpan(
  source: PivotSource,
  field: number,
  tables: readonly WorkbookTable[],
): ColumnSpan | null {
  if (source.invalid) return null;
  const model_field = "model" in source ? source.model.fields[field] : undefined;
  const range = sourceDataRange(model_field ? { table: model_field.table } : source, tables);
  if (range === null) return null;
  const offset = model_field
    ? (tables
        .find((table) => table.id === model_field.table)
        ?.columns.findIndex((column) => column.id === model_field.column) ?? -1)
    : field;
  const col = range.start.col + offset;
  if (offset < 0 || col > range.end.col) return null;
  return { sheet: range.sheet, col, startRow: range.start.row, endRow: range.end.row };
}
