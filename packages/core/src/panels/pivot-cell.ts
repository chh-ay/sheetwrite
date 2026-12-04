// What one cell of a worksheet pivot's output is: a value, a row or column
// label, a field caption, a value caption or a report filter, the row and
// column items that lead to it, and the field it names. Show Details,
// Generate GetPivotData, the PivotTable menu, a double-click, typing over a
// label and the +/- buttons read it. The engine answers from the layout it
// computed (`pivot/cell_path.rs`), so every report layout reads alike:
// compact, outline or tabular form per field, subtotals at the top or the
// bottom, blank lines, Σ Values on either axis and report filter rows.

import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";

/** One row or column item: field `field`, as the definition names it, holds `value`. */
export interface PivotItem {
  readonly field: number;
  readonly value: CellScalar;
}

/**
 * The part of a pivot a cell shows:
 *
 * - `value`: an aggregate, a subtotal or a grand total.
 * - `rowLabel` / `columnLabel`: an item's label, a subtotal's or "Grand Total".
 * - `rowHeader` / `columnHeader`: "Row Labels", "Column Labels" or a field caption.
 * - `valueHeader`: a value field's caption, such as "Sum of Revenue".
 * - `page`: a report filter row's caption or selection.
 * - `blank`: a cell of the report that shows nothing.
 */
type PivotCellArea =
  | "value"
  | "rowLabel"
  | "columnLabel"
  | "rowHeader"
  | "columnHeader"
  | "valueHeader"
  | "page"
  | "blank";

/** The engine's area codes (`CellArea` in cell_path.rs); 0 is outside the output. */
const AREAS: readonly (PivotCellArea | null)[] = [
  null,
  "page",
  "rowHeader",
  "columnHeader",
  "valueHeader",
  "rowLabel",
  "columnLabel",
  "value",
  "blank",
];
/** Info words before the item fields: area, slot, field axis, field depth, page field, item counts. */
const PATH_HEADER = 7;

/** A row or column field as one cell names it. */
interface PivotCellField {
  readonly axis: "rows" | "columns";
  /** The field, as the definition names it. */
  readonly field: number;
  /** Its position on the axis, 0 the outermost. */
  readonly level: number;
}

/** Where a computed pivot's output sits on its sheet. */
interface PivotOutputPlace {
  /** Top-left cell of the output. */
  readonly anchor: CellAddress;
  readonly rows: number;
  readonly cols: number;
}

export interface PivotCell {
  readonly sheet: SheetId;
  readonly pivot: PivotDefinition;
  readonly result: PivotOutputPlace;
  readonly area: PivotCellArea;
  /** The row items of the cell, outermost first; a label's stop at its own item. */
  readonly rowItems: readonly PivotItem[];
  /** The column items of the cell, outermost first; a label's stop at its own item. */
  readonly columnItems: readonly PivotItem[];
  /** The value field the cell shows or names, an index into `pivot.values`; null elsewhere. */
  readonly value: number | null;
  /**
   * The field of a label or an outline or tabular caption; null for "Grand
   * Total", a compact "Row Labels" or "Column Labels" and other cells. A
   * label of an item is the last item of its axis's items.
   */
  readonly field: PivotCellField | null;
  /** A report filter row's source field; null elsewhere. */
  readonly pageField: number | null;
}

/**
 * The cell of a computed worksheet pivot at `address`, or null outside every
 * pivot's output, on the default engine, and on a pivot that shows an error.
 * One engine call, which reads no output cells.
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
  const path = pivot && engine?.pivotCellPath(address.sheet, pivot.id, address.row, address.col);
  if (!pivot || !path) return null;

  const { record, info, keys } = path;
  const area = AREAS[info[0] ?? 0] ?? null;
  if (area === null) return null;
  const [slot = 0, axis = 0, depth = 0, page = 0, row_count = 0, col_count = 0] = info.subarray(1);
  const items = (start: number, count: number): PivotItem[] =>
    Array.from({ length: count }, (_, at) => ({
      field: info[PATH_HEADER + start + at] ?? 0,
      value: keys[start + at] ?? null,
    }));
  const row_items = items(0, row_count);
  const column_items = items(row_count, col_count);
  const fields = axis === 1 ? pivot.rows : pivot.columns;
  const named = axis === 0 ? undefined : fields[depth - 1];
  const field: PivotCellField | null =
    named === undefined
      ? null
      : { axis: axis === 1 ? "rows" : "columns", field: named, level: depth - 1 };
  // A label names its own item, or an ancestor's in a column to its left.
  const label_depth = field === null ? undefined : depth;
  return {
    sheet: address.sheet,
    pivot,
    result: {
      anchor: { sheet: address.sheet, row: record.row, col: record.col },
      rows: record.rows,
      cols: record.cols,
    },
    area,
    rowItems: area === "rowLabel" ? row_items.slice(0, label_depth) : row_items,
    columnItems: area === "columnLabel" ? column_items.slice(0, label_depth) : column_items,
    value: slot === 0 ? null : slot - 1,
    field,
    pageField: page === 0 ? null : page - 1,
  };
}
