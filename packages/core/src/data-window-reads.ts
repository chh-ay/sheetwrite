// Bulk reads of canonical data rows for UI code that inspects a source range
// (pivot field lists, slicers, chart and sort inference), one packed window per
// chunk. A custom store without `getDataWindow` gives its visible window.

import { PLAIN_LOOK } from "./cell-look.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellScalar } from "./types/cell.js";
import type { CellAddress, SheetId } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Store, VisibleWindowView } from "./types/store.js";
import type { Style } from "./types/style.js";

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

/** Visits a cell's resolved value and what it looks like; returns false to stop the scan. */
export type CellVisitor = (value: CellScalar, look: PaintedStyle) => boolean;

export function readDataWindow(
  store: Store,
  sheet: SheetId,
  rows: { start: number; end: number },
  cols: readonly number[],
): VisibleWindowView {
  return store.getDataWindow?.(sheet, rows, cols) ?? store.getVisibleWindow(sheet, rows, cols);
}

/**
 * The whole format behind each of `window.styles`, that of a conditional format included. A
 * store without Sheetwrite's engine gives only looks, so there the list is empty.
 */
export function windowFormats(store: Store, window: VisibleWindowView): readonly Style[] {
  return storeEngine(store)?.formatsOf(window) ?? [];
}

/** What a cell looks like: its own format, or that of its column. */
export function shownLook(store: Store, { sheet, row, col }: CellAddress): PaintedStyle {
  const { styles, styleIds: places } = readDataWindow(store, sheet, { start: row, end: row + 1 }, [
    col,
  ]);
  return styles[places[0] ?? 0] ?? PLAIN_LOOK;
}

/** A cell's own format, or `null` where it has none, and what it looks like. */
export interface CellFormat {
  readonly own: Style | null;
  readonly look: PaintedStyle;
}

interface FormatRun {
  readonly start: number;
  readonly end: number;
  readonly formats: readonly CellFormat[];
}

/** The formats of a sheet's cells, for a caller that goes down the rows of some columns. */
export class CellFormats {
  private readonly run_of_column = new Map<number, FormatRun>();

  constructor(
    private readonly store: Store,
    private readonly sheet: Pick<Sheet, "id" | "rowCount" | "columns">,
  ) {}

  at(row: number, col: number): CellFormat {
    const { rowCount: row_count, columns } = this.sheet;
    if (row >= row_count || col >= columns.length) return UNFORMATTED;

    let run = this.run_of_column.get(col);
    if (run === undefined || row < run.start || row >= run.end) {
      run = this.read_run(col, row, Math.min(row_count, row + COLUMN_SCAN_CHUNK_ROWS));
      this.run_of_column.set(col, run);
    }

    return run.formats[row - run.start] ?? UNFORMATTED;
  }

  private read_run(col: number, start: number, end: number): FormatRun {
    const { id } = this.sheet;
    const window = readDataWindow(this.store, id, { start, end }, [col]);
    const places = Array.from({ length: end - start }, (_, offset) => ({
      row: start + offset,
      col,
    }));
    const cells =
      storeEngine(this.store)?.captureResolvedCells(id, places) ??
      places.map(({ row }) => this.store.getCell({ sheet: id, row, col }));
    const formats = cells.map(({ style: own }, offset) => ({
      own,
      look: window.styles[window.styleIds[offset] ?? 0] ?? PLAIN_LOOK,
    }));
    return { start, end, formats };
  }
}

const UNFORMATTED: CellFormat = { own: null, look: PLAIN_LOOK };

/** Visit the cells of a column span top to bottom. */
export function scanColumnValues(store: Store, span: ColumnSpan, visit: CellVisitor): void {
  const { sheet, col, startRow: start_row, endRow: end_row } = span;
  const columns = [col];

  for (let chunk_start = start_row; chunk_start <= end_row; chunk_start += COLUMN_SCAN_CHUNK_ROWS) {
    const chunk_end = Math.min(end_row + 1, chunk_start + COLUMN_SCAN_CHUNK_ROWS);
    const window = readDataWindow(store, sheet, { start: chunk_start, end: chunk_end }, columns);

    for (let row = chunk_start; row < chunk_end; row++) {
      const index = row - chunk_start;
      const look = window.styles[window.styleIds[index] ?? 0] ?? PLAIN_LOOK;
      if (!visit(window.values[index] ?? null, look)) return;
    }
  }
}

/** Visit the cells of a row span left to right. */
export function scanRowValues(store: Store, span: RowSpan, visit: CellVisitor): void {
  const { sheet, row, startCol: start_col, endCol: end_col } = span;
  const width = Math.max(0, end_col - start_col + 1);
  const columns = Array.from({ length: width }, (_, offset) => start_col + offset);
  const window = readDataWindow(store, sheet, { start: row, end: row + 1 }, columns);

  for (let offset = 0; offset < width; offset++) {
    const look = window.styles[window.styleIds[offset] ?? 0] ?? PLAIN_LOOK;
    if (!visit(window.values[offset] ?? null, look)) return;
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
