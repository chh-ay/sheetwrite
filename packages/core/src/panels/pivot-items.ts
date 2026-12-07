// The items of one source field of a pivot: the distinct values its data
// rows hold, which a filter keeps or Clear Filters shows again.

import { scanColumnValues } from "../data-window-reads.js";
import { sourceFieldSpan } from "../pivot-source-cells.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellScalar } from "../types/cell.js";
import type { Grid } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import { compareScalars, MAX_FILTER_VALUES } from "./pivot-model.js";

/**
 * Distinct values of source field `field` of `pivot`, sorted as Excel lists
 * them, at most one more than a filter may keep, so an overflow is visible
 * without reading every row twice.
 */
export function pivotFieldItems(grid: Grid, pivot: PivotDefinition, field: number): CellScalar[] {
  const tables = grid.store.getWorkbook().sheets.flatMap((candidate) => candidate.tables ?? []);
  const span = sourceFieldSpan(pivot.source, field, tables);
  if (span === null) return [];

  // Related fields can be blank because a fact key has no matching row.
  const is_model_field = "model" in pivot.source && pivot.source.model.fields[field] !== undefined;
  const seen = new Set<CellScalar>(is_model_field ? [null] : []);
  const keep = (value: CellScalar): boolean => {
    seen.add(value);
    return seen.size <= MAX_FILTER_VALUES;
  };

  // The engine scans the source rows in one call; a custom store, or a
  // paged sheet that is not fully loaded, is read through data windows.
  const engine = storeEngine(grid.store);
  if (engine && engine.queryCapability(span.sheet).status === "complete") {
    const rows = { start: span.startRow, end: span.endRow + 1 };
    // The engine keeps 0 and -0 apart and the Set merges them, so one more
    // value still shows an overflow.
    const limit = MAX_FILTER_VALUES + 2;
    for (const value of engine.distinctValues(span.sheet, span.col, limit, rows)) {
      if (!keep(value)) break;
    }
  } else {
    scanColumnValues(grid.store, span, keep);
  }

  return [...seen].sort(compareScalars);
}
