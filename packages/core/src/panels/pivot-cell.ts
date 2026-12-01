// What one cell of a worksheet pivot's output is: a value, a row or column
// label, a field caption or a value caption, and the row and column items
// that lead to it. Show Details, Generate GetPivotData, the PivotTable menu
// and a double-click read it. The engine lays the output out (`layout` and
// `header_cell` in `pivot.rs`); this reads the same cells back, with the
// engine's row depths for the rows whose labels share one column.

import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition, PivotResultView } from "../types/pivot.js";

/** One row or column item: source field `field` holds `value`. */
export interface PivotItem {
  readonly field: number;
  readonly value: CellScalar;
}

/**
 * The part of a pivot a cell shows:
 *
 * - `value`: an aggregate, a subtotal or a grand total.
 * - `rowLabel` / `columnLabel`: an item's label, or a Total caption.
 * - `rowHeader` / `columnHeader`: "Row Labels", "Column Labels" or a tabular field caption.
 * - `valueHeader`: a value field's caption, such as "Sum of Revenue".
 * - `blank`: a header cell that shows nothing.
 */
export type PivotCellArea =
  | "value"
  | "rowLabel"
  | "columnLabel"
  | "rowHeader"
  | "columnHeader"
  | "valueHeader"
  | "blank";

/** A row or column field as one cell names it. */
export interface PivotCellField {
  readonly axis: "rows" | "columns";
  /** The source field. */
  readonly field: number;
  /** Its position on the axis, 0 the outermost. */
  readonly level: number;
}

export interface PivotCell {
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
  readonly result: PivotResultView;
  readonly area: PivotCellArea;
  /** The row items of the cell's output row, outermost first; empty in a header or a grand total row. */
  readonly rowItems: readonly PivotItem[];
  /** The column items of the cell's output column, outermost first; empty over the labels or in a grand total. */
  readonly columnItems: readonly PivotItem[];
  /** The value field the cell shows or names, an index into `pivot.values`; null elsewhere. */
  readonly value: number | null;
  /**
   * The field of a label or a tabular field caption. A label of an item is
   * the last item of its axis's items. Null for a Total caption and a
   * compact "Row Labels" or "Column Labels".
   */
  readonly field: PivotCellField | null;
}

const TOTAL_LABEL = "Total";
const GRAND_TOTAL_LABEL = "Grand Total";

/**
 * The depth of each column position of `result`: 0 for the grand total, `n`
 * for an item of the `n`th column field. A subtotal shows "Total" at its own
 * depth with blanks below it, the grand total "Grand Total" at the top.
 */
function column_depth(
  pivot: PivotDefinition,
  result: PivotResultView,
  col: number,
): number {
  const width = pivot.columns.length;
  for (let level = 0; level < width; level++) {
    const label = result.cells[(1 + level) * result.cols + col];
    const caption = level === 0 ? GRAND_TOTAL_LABEL : TOTAL_LABEL;
    if (label !== caption) continue;
    let below = level + 1;
    while (below < width && (result.cells[(1 + below) * result.cols + col] ?? "") === "") below++;
    if (below === width) return level;
  }
  return width;
}

/** The column items of output column `col`, a value column. */
function column_items(pivot: PivotDefinition, result: PivotResultView, col: number): PivotItem[] {
  const depth = column_depth(pivot, result, col);
  const items: PivotItem[] = [];
  for (let level = 0; level < depth; level++) {
    const field = pivot.columns[level];
    if (field === undefined) break;
    items.push({ field, value: result.cells[(1 + level) * result.cols + col] ?? null });
  }
  return items;
}

/**
 * The row items of data row `data_row` (counted below the header): a
 * tabular row repeats its outer labels in its label columns; a compact row
 * shows its own label, and each outer item is the nearest row above at the
 * next depth up, as subtotals come before their items.
 */
function row_items(
  pivot: PivotDefinition,
  result: PivotResultView,
  depths: Uint32Array,
  data_row: number,
): PivotItem[] {
  const depth = depths[data_row] ?? 0;
  const label = (row: number, col: number): CellScalar =>
    result.cells[(result.headerRows + row) * result.cols + col] ?? null;
  const items: PivotItem[] = [];
  if (pivot.layout === "tabular") {
    for (let level = 0; level < depth; level++) {
      const field = pivot.rows[level];
      if (field !== undefined) items.push({ field, value: label(data_row, level) });
    }
    return items;
  }

  let wanted = depth;
  for (let row = data_row; row >= 0 && wanted > 0; row--) {
    if (depths[row] !== wanted) continue;
    const field = pivot.rows[wanted - 1];
    if (field !== undefined) items.unshift({ field, value: label(row, 0) });
    wanted--;
  }
  return items;
}

/**
 * The cell of a computed worksheet pivot at `address`, or null outside every
 * pivot's output, on the default engine, and on a pivot that shows an error.
 */
export function pivotCellAt(grid: Grid, address: CellAddress): PivotCell | null {
  const engine = storeEngine(grid.store);
  const hit = engine
    ?.pivotOutputs(address.sheet)
    .find(
      ({ range }) =>
        address.row >= range.start.row &&
        address.row <= range.end.row &&
        address.col >= range.start.col &&
        address.col <= range.end.col,
    );
  const pivot = grid.getPivots(address.sheet).find((candidate) => candidate.id === hit?.id);
  const result = pivot ? grid.getPivotResult(address.sheet, pivot.id) : null;
  if (!engine || !pivot || result?.status !== "ok" || result.headerRows === 0) return null;

  const row = address.row - result.anchor.row;
  const col = address.col - result.anchor.col;
  const value_slots = Math.max(1, pivot.values.length);
  const offset = col - result.labelCols;
  const slot = offset >= 0 && offset % value_slots < pivot.values.length ? offset % value_slots : null;
  const columns = pivot.columns.length;
  const tabular = pivot.layout === "tabular";
  const base = { sheet: address.sheet, pivot, result };

  if (row < result.headerRows) {
    const last = row === result.headerRows - 1;
    if (col < result.labelCols) {
      if (row === 0 && col === 0 && columns > 0 && pivot.values.length === 1 && !last) {
        return { ...base, area: "valueHeader", rowItems: [], columnItems: [], value: 0, field: null };
      }
      const field = tabular ? pivot.rows[col] : undefined;
      return {
        ...base,
        area: last ? "rowHeader" : "blank",
        rowItems: [],
        columnItems: [],
        value: null,
        field: last && field !== undefined ? { axis: "rows", field, level: col } : null,
      };
    }

    if (columns > 0 && row === 0) {
      const field = tabular ? pivot.columns[offset] : undefined;
      return {
        ...base,
        area: tabular && field === undefined ? "blank" : "columnHeader",
        rowItems: [],
        columnItems: [],
        value: null,
        field: field === undefined ? null : { axis: "columns", field, level: offset },
      };
    }
    const items = column_items(pivot, result, col);
    if (columns > 0 && row <= columns) {
      const level = row - 1;
      const field = level < items.length ? pivot.columns[level] : undefined;
      return {
        ...base,
        area: "columnLabel",
        rowItems: [],
        columnItems: items.slice(0, level + 1),
        value: null,
        field: field === undefined ? null : { axis: "columns", field, level },
      };
    }
    return {
      ...base,
      area: slot === null ? "blank" : "valueHeader",
      rowItems: [],
      columnItems: items,
      value: slot,
      field: null,
    };
  }

  const data_row = row - result.headerRows;
  const depths =
    pivot.rows.length > 0 ? engine.pivotRowDepths(address.sheet, pivot.id) : new Uint32Array(0);
  const items = depths === null ? [] : row_items(pivot, result, depths, data_row);
  if (col < result.labelCols) {
    const level = tabular ? col : items.length - 1;
    const field = level >= 0 && level < items.length ? pivot.rows[level] : undefined;
    return {
      ...base,
      area: "rowLabel",
      rowItems: items.slice(0, level + 1),
      columnItems: [],
      value: null,
      field: field === undefined ? null : { axis: "rows", field, level },
    };
  }
  return {
    ...base,
    area: "value",
    rowItems: items,
    columnItems: columns > 0 ? column_items(pivot, result, col) : [],
    value: slot,
    field: null,
  };
}
