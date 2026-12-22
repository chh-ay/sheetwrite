// One pivot's record in the engine's `pivotStatus` array. The store
// reads it for results and output rectangles, the window reader for the
// value cells that a value field's number format styles, and the grid for
// the cells its PivotTable style draws.

import type { PivotDefinition } from "../types/pivot.js";

/** One computed pivot's output and the row depths of the data rows a window shows. */
export interface PivotStyleLayout {
  readonly pivot: PivotDefinition;
  /** The output's top-left cell. */
  readonly row: number;
  readonly col: number;
  readonly shape: PivotStatusRecord;
  /** Axis depth of data row `n` (counted below the header rows), or undefined outside the read. */
  depthAt(dataRow: number): number | undefined;
  /** Whether output cell (`row`, `col`) shows a +/- button, inside the read rows. */
  buttonAt(row: number, col: number): boolean;
}

/** `pivotStatus` values per pivot: error, row, col, rows, cols, headerRows, labelCols, pageRows, reportCols. */
const PIVOT_STATUS_STRIDE = 9;

/** Where one pivot's output is, and its header rows and label columns. */
export interface PivotStatusRecord {
  /** 0 when the output rendered; otherwise the anchor shows an error. */
  readonly error: number;
  readonly row: number;
  readonly col: number;
  readonly rows: number;
  readonly cols: number;
  /** Rows above the first data row: the report filter rows, then the column headers. */
  readonly headerRows: number;
  readonly labelCols: number;
  /** The report filter rows and the blank row below them; 0 without report filters. */
  readonly pageRows: number;
  /** The columns below the report filter rows; `cols` is larger when those rows are wider. */
  readonly reportCols: number;
}

/** The record of the pivot at `index` in the sheet's payload, or null past the end. */
export function pivotStatusAt(status: Uint32Array, index: number): PivotStatusRecord | null {
  const base = index * PIVOT_STATUS_STRIDE;
  if (base + PIVOT_STATUS_STRIDE > status.length) return null;
  const at = (offset: number): number => status[base + offset] ?? 0;
  return {
    error: at(0),
    row: at(1),
    col: at(2),
    rows: at(3),
    cols: at(4),
    headerRows: at(5),
    labelCols: at(6),
    pageRows: at(7),
    reportCols: at(8),
  };
}
