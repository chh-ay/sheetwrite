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
import type { PivotDefinition } from "../types/pivot.js";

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
type PivotCellArea =
  | "value"
  | "rowLabel"
  | "columnLabel"
  | "rowHeader"
  | "columnHeader"
  | "valueHeader"
  | "blank";

/** A row or column field as one cell names it. */
interface PivotCellField {
  readonly axis: "rows" | "columns";
  /** The source field. */
  readonly field: number;
  /** Its position on the axis, 0 the outermost. */
  readonly level: number;
}

/**
 * Where a computed pivot's output sits, and the cells that name its items:
 * the header rows and the label columns, read without its value cells.
 */
interface PivotOutputLayout {
  /** Top-left cell of the output. */
  readonly anchor: CellAddress;
  readonly rows: number;
  readonly cols: number;
  readonly headerRows: number;
  readonly labelCols: number;
  /** The header rows, row-major: `headerRows * cols` values. */
  readonly header: readonly CellScalar[];
}

export interface PivotCell {
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
  readonly result: PivotOutputLayout;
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
function column_depth(pivot: PivotDefinition, result: PivotOutputLayout, col: number): number {
  const width = pivot.columns.length;
  for (let level = 0; level < width; level++) {
    const label = result.header[(1 + level) * result.cols + col];
    const caption = level === 0 ? GRAND_TOTAL_LABEL : TOTAL_LABEL;
    if (label !== caption) continue;
    let below = level + 1;
    while (below < width && (result.header[(1 + below) * result.cols + col] ?? "") === "") below++;
    if (below === width) return level;
  }
  return width;
}

/** The column items of output column `col`, a value column. */
function column_items(pivot: PivotDefinition, result: PivotOutputLayout, col: number): PivotItem[] {
  const depth = column_depth(pivot, result, col);
  const items: PivotItem[] = [];
  for (let level = 0; level < depth; level++) {
    const field = pivot.columns[level];
    if (field === undefined) break;
    items.push({ field, value: result.header[(1 + level) * result.cols + col] ?? null });
  }
  return items;
}

/** Reads the label of data row `row` (counted below the header) in label column `col`. */
type LabelReader = (row: number, col: number) => CellScalar;

/**
 * The row items of data row `row` (counted below the header): a tabular row
 * repeats its outer labels in its label columns; a compact row shows its own
 * label, and each outer item is the nearest row above it one depth up, as
 * subtotals come before their items. It reads one label per level.
 */
function row_items(output: PivotOutput, row: number): PivotItem[] {
  const { pivot, depths, label } = output;
  const depth = depths[row] ?? 0;
  const items: PivotItem[] = [];
  if (pivot.layout === "tabular") {
    for (let level = 0; level < depth; level++) {
      const field = pivot.rows[level];
      if (field !== undefined) items.push({ field, value: label(row, level) });
    }
    return items;
  }

  let wanted = depth;
  for (let at = row; at >= 0 && wanted > 0; at--) {
    if (depths[at] !== wanted) continue;
    const field = pivot.rows[wanted - 1];
    if (field !== undefined) items.unshift({ field, value: label(at, 0) });
    wanted--;
  }
  return items;
}

/**
 * The row items of every data row of `output`, top to bottom: one read of
 * its label columns and one pass, for Show Details, which needs them all.
 */
export function pivotRowPaths(grid: Grid, output: PivotOutput): PivotItem[][] {
  const { pivot, result, depths } = output;
  const labels = read_cells(
    grid,
    output.sheet,
    { start: result.anchor.row + result.headerRows, end: result.anchor.row + result.rows },
    Array.from({ length: result.labelCols }, (_, offset) => result.anchor.col + offset),
  );
  const label = (row: number, col: number): CellScalar =>
    labels[row * result.labelCols + col] ?? null;
  const tabular = pivot.layout === "tabular";
  const paths: PivotItem[][] = [];
  let open: PivotItem[] = [];
  for (let row = 0; row < depths.length; row++) {
    const depth = depths[row] ?? 0;
    const items: PivotItem[] = [];
    for (let level = 0; level < depth; level++) {
      const field = pivot.rows[level];
      if (field === undefined) break;
      const value = tabular
        ? label(row, level)
        : level === depth - 1
          ? label(row, 0)
          : (open[level]?.value ?? null);
      items.push({ field, value });
    }
    open = items;
    paths.push(items);
  }
  return paths;
}

/** One computed worksheet pivot's output, read once, to look up many of its cells. */
export interface PivotOutput {
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
  readonly result: PivotOutputLayout;
  /** The axis depth of each data row (see `pivotRowLayout` in data-engine.ts). */
  readonly depths: Uint32Array;
  /** Reads one label of a data row; the cell reader `pivotOutputCell` uses. */
  readonly label: LabelReader;
}

/** The values of rows `start` to `end` (exclusive) in columns `cols` of `sheet`, row-major. */
function read_cells(
  grid: Grid,
  sheet: SheetId,
  rows: { start: number; end: number },
  cols: readonly number[],
): CellScalar[] {
  if (rows.end <= rows.start || cols.length === 0) return [];
  const window = grid.store.getDataWindow?.(sheet, rows, cols);
  if (window) return Array.from(window.values);
  const values: CellScalar[] = [];
  for (let row = rows.start; row < rows.end; row++) {
    for (const col of cols) values.push(grid.store.getCell({ sheet, row, col }).resolved);
  }
  return values;
}

/**
 * The computed worksheet pivot whose output holds `address`, or null outside
 * every pivot's output, on the default engine, and on a pivot that shows an
 * error or nothing. It reads the header rows only; labels are read as asked,
 * so a long pivot costs neither its labels nor its values.
 */
export function pivotOutputAt(grid: Grid, address: CellAddress): PivotOutput | null {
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
  const placed = pivot ? engine?.pivotRowLayout(address.sheet, pivot.id) : null;
  if (!pivot || !placed || placed.record.headerRows === 0) return null;

  const { record, depths } = placed;
  const { sheet } = address;
  const result: PivotOutputLayout = {
    anchor: { sheet, row: record.row, col: record.col },
    rows: record.rows,
    cols: record.cols,
    headerRows: record.headerRows,
    labelCols: record.labelCols,
    header: read_cells(
      grid,
      sheet,
      { start: record.row, end: record.row + record.headerRows },
      Array.from({ length: record.cols }, (_, offset) => record.col + offset),
    ),
  };
  const label: LabelReader = (row, col) =>
    grid.store.getCell({ sheet, row: record.row + record.headerRows + row, col: record.col + col })
      .resolved;
  return { sheet, pivot, result, depths, label };
}

/** The cell at output row `row`, column `col` (from the anchor) of `output`. */
export function pivotOutputCell(output: PivotOutput, row: number, col: number): PivotCell {
  const { pivot, result } = output;
  const value_slots = Math.max(1, pivot.values.length);
  const offset = col - result.labelCols;
  const slot =
    offset >= 0 && offset % value_slots < pivot.values.length ? offset % value_slots : null;
  const columns = pivot.columns.length;
  const tabular = pivot.layout === "tabular";
  const base = { sheet: output.sheet, pivot, result };

  if (row < result.headerRows) {
    const last = row === result.headerRows - 1;
    if (col < result.labelCols) {
      if (row === 0 && col === 0 && columns > 0 && pivot.values.length === 1 && !last) {
        return {
          ...base,
          area: "valueHeader",
          rowItems: [],
          columnItems: [],
          value: 0,
          field: null,
        };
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

  const items = row_items(output, row - result.headerRows);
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

/**
 * The cell of a computed worksheet pivot at `address`, or null outside every
 * pivot's output, on the default engine, and on a pivot that shows an error.
 */
export function pivotCellAt(grid: Grid, address: CellAddress): PivotCell | null {
  const output = pivotOutputAt(grid, address);
  return output === null
    ? null
    : pivotOutputCell(
        output,
        address.row - output.result.anchor.row,
        address.col - output.result.anchor.col,
      );
}
