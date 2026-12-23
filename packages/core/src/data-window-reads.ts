// Bulk reads of canonical data rows for UI code that inspects a source range
// (pivot field lists, slicers, chart and sort inference). A store with
// `getDataWindow` is read one packed window per chunk; a custom store without
// it is read through `getCell`, its single-cell contract.

import type { CellScalar, CellStyle } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";
import type { Store } from "./types/store.js";

/** Rows one window covers, so an early stop wastes at most one chunk of reads. */
const COLUMN_SCAN_CHUNK_ROWS = 4096;

/** One column over an inclusive band of canonical data rows. */
export interface ColumnSpan {
  readonly sheet: SheetId;
  readonly col: number;
  readonly startRow: number;
  readonly endRow: number;
}

/** One canonical data row over an inclusive band of columns. */
export interface RowSpan {
  readonly sheet: SheetId;
  readonly row: number;
  readonly startCol: number;
  readonly endCol: number;
}

/** Visits a cell's resolved value and its own style; returns false to stop the scan. */
export type CellVisitor = (value: CellScalar, own: CellStyle | undefined) => boolean;

interface StyleRun {
  readonly start: number;
  readonly end: number;
  readonly styles: readonly CellStyle[];
  readonly styleIds: ArrayLike<number>;
}

/** The own styles of a sheet's cells, for a caller that goes down the rows of some columns. */
export class OwnStyles {
  private readonly run_of_column = new Map<number, StyleRun>();

  constructor(
    private readonly store: Store,
    private readonly sheet: Pick<Sheet, "id" | "rowCount" | "columns">,
  ) {}

  /** None past the sheet's end. */
  at(row: number, col: number): CellStyle | undefined {
    const { id, rowCount: row_count, columns } = this.sheet;
    if (row >= row_count || col >= columns.length) return undefined;

    let run = this.run_of_column.get(col);
    if (run === undefined || row < run.start || row >= run.end) {
      const rows = { start: row, end: Math.min(row_count, row + COLUMN_SCAN_CHUNK_ROWS) };
      const window = this.store.getDataWindow?.(id, rows, [col]);
      if (!window) return this.store.getCell({ sheet: id, row, col }).style;

      run = { ...rows, styles: window.styles, styleIds: window.styleIds };
      this.run_of_column.set(col, run);
    }

    return run.styles[run.styleIds[row - run.start] ?? 0];
  }
}

/** Visit the cells of a column span top to bottom. */
export function scanColumnValues(store: Store, span: ColumnSpan, visit: CellVisitor): void {
  const { sheet, col, startRow: start_row, endRow: end_row } = span;
  const columns = [col];

  for (let chunk_start = start_row; chunk_start <= end_row; chunk_start += COLUMN_SCAN_CHUNK_ROWS) {
    const chunk_end = Math.min(end_row + 1, chunk_start + COLUMN_SCAN_CHUNK_ROWS);
    const window = store.getDataWindow?.(sheet, { start: chunk_start, end: chunk_end }, columns);

    for (let row = chunk_start; row < chunk_end; row++) {
      const index = row - chunk_start;
      const keep_going = window
        ? visit(window.values[index] ?? null, window.styles[window.styleIds[index] ?? 0])
        : visit_cell(store, sheet, row, col, visit);
      if (!keep_going) return;
    }
  }
}

/** Visit the cells of a row span left to right. */
export function scanRowValues(store: Store, span: RowSpan, visit: CellVisitor): void {
  const { sheet, row, startCol: start_col, endCol: end_col } = span;
  const width = Math.max(0, end_col - start_col + 1);
  const columns = Array.from({ length: width }, (_, offset) => start_col + offset);
  const window = store.getDataWindow?.(sheet, { start: row, end: row + 1 }, columns);

  for (let offset = 0; offset < width; offset++) {
    const keep_going = window
      ? visit(window.values[offset] ?? null, window.styles[window.styleIds[offset] ?? 0])
      : visit_cell(store, sheet, row, start_col + offset, visit);
    if (!keep_going) return;
  }
}

/** Resolved values of a row span, left to right. */
export function readRowValues(store: Store, span: RowSpan): CellScalar[] {
  const values: CellScalar[] = [];
  scanRowValues(store, span, (value) => {
    values.push(value);
    return true;
  });
  return values;
}

/** `visit` one cell read through `Store.getCell`, for a store without data windows. */
function visit_cell(
  store: Store,
  sheet: SheetId,
  row: number,
  col: number,
  visit: CellVisitor,
): boolean {
  const cell = store.getCell({ sheet, row, col });
  return visit(cell.resolved, cell.style);
}
