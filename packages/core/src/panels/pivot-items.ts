// The items of one source field of a pivot: the distinct values its data
// rows hold, which a filter keeps or Clear Filters shows again.

import { scanColumnValues } from "../data-window-reads.js";
import { LISTED_ITEMS_MAX } from "../pivot-item-choice.js";
import { sourceFieldSpan } from "../pivot-source-cells.js";
import { pivotOwner } from "../pivot.js";
import { storeEngine } from "../store/engine-registry.js";
import { sortScalars } from "../text-order.js";
import type { CellScalar } from "../types/cell.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";

/**
 * At most `limit` distinct values of model field `field` of `pivot`, read by
 * the engine, for a field no sheet cells hold: a stored table's column or a
 * calculated column. Undefined for another field, or before the engine can.
 */
export function engineFieldItems(
  grid: Grid,
  pivot: PivotDefinition,
  field: number,
  limit: number,
): CellScalar[] | undefined {
  if (!("model" in pivot.source) || pivot.source.model.fields[field] === undefined)
    return undefined;
  const owner = pivotOwner(grid.store.getWorkbook().sheets, pivot.id);
  return owner && storeEngine(grid.store)?.modelFieldItems(owner.id, pivot.id, field, limit);
}

/**
 * Distinct values of source field `field` of `pivot`, sorted as Excel lists
 * them, at most one more than a filter may keep, so an overflow is visible
 * without reading every row twice.
 */
export function pivotFieldItems(grid: Grid, pivot: PivotDefinition, field: number): CellScalar[] {
  const sheets = grid.store.getWorkbook().sheets;
  const tables = sheets.flatMap((candidate) => candidate.tables ?? []);
  const span = sourceFieldSpan(pivot.source, field, tables);
  // Related fields can be blank because a fact key has no matching row.
  const is_model_field = "model" in pivot.source && pivot.source.model.fields[field] !== undefined;
  if (span === null) {
    // A stored table's or a calculated column's field has no cells: the engine reads it.
    const items = engineFieldItems(grid, pivot, field, LISTED_ITEMS_MAX + 1);
    return items ? sortScalars(new Set<CellScalar>([null, ...items])) : [];
  }
  const seen = new Set<CellScalar>(is_model_field ? [null] : []);
  const keep = (value: CellScalar): boolean => {
    seen.add(value);
    return seen.size <= LISTED_ITEMS_MAX;
  };

  // The engine scans the source rows in one call; a custom store, or a
  // paged sheet that is not fully loaded, is read through data windows.
  const engine = storeEngine(grid.store);
  if (engine && engine.queryCapability(span.sheet).status === "complete") {
    const rows = { start: span.startRow, end: span.endRow + 1 };
    // The engine keeps 0 and -0 apart and the Set merges them, so one more
    // value still shows an overflow.
    const limit = LISTED_ITEMS_MAX + 2;
    for (const value of engine.distinctValues(span.sheet, span.col, limit, rows)) {
      if (!keep(value)) break;
    }
  } else {
    scanColumnValues(grid.store, span, keep);
  }

  return sortScalars(seen);
}
