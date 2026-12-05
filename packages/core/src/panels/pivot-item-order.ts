// Excel's manual item order: typing the name of another item of the same
// field over an item's label moves that item there, and the field keeps the
// new order instead of its sort.
// https://support.microsoft.com/en-us/excel/rename-a-field-or-item-in-a-pivottable-or-pivotchart

import type { CellScalar } from "../types/cell.js";
import type { CellAddress } from "../types/coordinates.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import { type PivotCell, pivotCellAt } from "./pivot-cell.js";
import { isSamePivotItem } from "./pivot-expand.js";
import { scalarLabel } from "./pivot-model.js";

/** One item of a field and the text its label shows. */
interface ShownItem {
  readonly value: CellScalar;
  readonly text: string;
}

/**
 * The items of the field the label `cell` at `address` names, in the order
 * the output shows them, read along the label's column (a row field) or row
 * (a column field), each with its label's text; then the items of `others`
 * the output does not show (filtered out, or under a collapsed item), with
 * their custom name or value as text.
 */
function field_items(
  grid: Grid,
  cell: PivotCell,
  address: CellAddress,
  others: readonly CellScalar[],
): ShownItem[] {
  const target = cell.field;
  if (target === null) return [];
  const on_rows = target.axis === "rows";
  const { anchor, rows, cols } = cell.result;
  const items: ShownItem[] = [];
  const known = (value: CellScalar) => items.some((item) => isSamePivotItem(item.value, value));
  for (let offset = 0; offset < (on_rows ? rows : cols); offset++) {
    const at = on_rows
      ? { ...address, row: anchor.row + offset }
      : { ...address, col: anchor.col + offset };
    const other = pivotCellAt(grid, at);
    if (other?.field?.field !== target.field || other.area !== cell.area) continue;
    const item = (on_rows ? other.rowItems : other.columnItems).at(-1);
    if (item && !known(item.value)) items.push({ value: item.value, text: grid.getCellText(at) });
  }
  const names = (cell.pivot.itemNames ?? []).filter((entry) => entry.field === target.field);
  for (const value of others) {
    if (known(value)) continue;
    const name = names.find((entry) => isSamePivotItem(entry.item, value))?.name;
    items.push({ value, text: name ?? scalarLabel(value) });
  }
  return items;
}

/**
 * The pivot after typing `name` over the item label `cell` at `address`
 * when another item of its field shows `name` (without case): that item
 * moves to this label's place, the items between shift by one, and the
 * field's order becomes manual. Null when no other item shows `name`, so
 * the text renames the item instead. `others` lists the field's items,
 * for those the output does not show.
 */
export function movedPivotItem(
  grid: Grid,
  cell: PivotCell,
  address: CellAddress,
  name: string,
  others: readonly CellScalar[],
): PivotDefinition | null {
  const target = cell.field;
  const own = (target?.axis === "rows" ? cell.rowItems : cell.columnItems).at(-1);
  if (target === null || own === undefined) return null;
  const items = field_items(grid, cell, address, others);
  const wanted = name.toLowerCase();
  const from = items.findIndex(
    (item) => item.text.toLowerCase() === wanted && !isSamePivotItem(item.value, own.value),
  );
  const to = items.findIndex((item) => isSamePivotItem(item.value, own.value));
  const moved = items[from];
  if (moved === undefined || to < 0) return null;

  const order = items.map((item) => item.value);
  order.splice(from, 1);
  order.splice(to, 0, moved.value);
  const { pivot } = cell;
  const settings = pivot.fields?.find((entry) => entry.field === target.field);
  const next: PivotDefinition = {
    ...pivot,
    fields: [
      ...(pivot.fields ?? []).filter((entry) => entry.field !== target.field),
      { ...settings, field: target.field, itemOrder: order },
    ],
  };
  // A manual order replaces the field's sort, as moving an item does in Excel.
  const sort = (pivot.sort ?? []).filter((entry) => entry.field !== target.field);
  if (sort.length > 0) next.sort = sort;
  else delete next.sort;
  return next;
}
