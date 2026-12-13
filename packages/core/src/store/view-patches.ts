/**
 * Patch builders for the view operations that both the store and the grid
 * expose, so the two apply the same rules: sort keys and filters are copied,
 * and a request that changes nothing builds no patch.
 */
import { markOwnedArray } from "../json-bytes.js";
import { cloneColumnFilter, cloneJsonValue } from "../plain-data.js";
import type { ColumnFilter } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DocumentOp, Sheet, SortKey } from "../types/document.js";
import type { WorkbookTable } from "../types/table.js";

/** The patch that sets the view sort of `sheet`; empty `keys` clear it. */
export function viewSortPatch(sheet: SheetId, keys: readonly SortKey[]): DocumentOp {
  return {
    op: "setSheetMeta",
    sheet,
    patch: { sortKeys: keys.map((key) => ({ ...key })) },
  };
}

/**
 * The patch that sets or, for a null `filter`, removes the filter of `col`;
 * null when there is no filter to remove.
 */
export function columnFilterPatch(
  meta: Sheet,
  col: number,
  filter: ColumnFilter | null,
): DocumentOp | null {
  const filters = new Map(meta.filters ?? []);
  if (filter === null) {
    if (!filters.delete(col)) return null;
  } else {
    filters.set(col, owned_filter_copy(filter));
  }

  return { op: "setSheetMeta", sheet: meta.id, patch: { filters: [...filters] } };
}

/**
 * The patch that sets or, for a null `filter`, removes the filter of the
 * table column at sheet column `col`; null when there is no filter to remove
 * or no such column.
 */
export function tableColumnFilterPatch(
  table: WorkbookTable,
  col: number,
  filter: ColumnFilter | null,
): Extract<DocumentOp, { op: "updateTable" }> | null {
  const index = col - table.range.start.col;
  const column = table.columns[index];
  if (!column || (filter === null && column.filter === undefined)) return null;

  const columns = table.columns.map((candidate, at) => {
    if (at !== index) return candidate;
    const { filter: _removed, ...rest } = candidate;
    return filter === null ? rest : { ...rest, filter: owned_filter_copy(filter) };
  });
  return { op: "updateTable", sheet: table.range.sheet, tableId: table.id, patch: { columns } };
}

/** The patch that removes every column filter of `table`; null when it has none. */
export function clearTableFiltersPatch(
  table: WorkbookTable,
): Extract<DocumentOp, { op: "updateTable" }> | null {
  if (!table.columns.some((column) => column.filter !== undefined)) return null;
  const columns = table.columns.map(({ filter: _removed, ...rest }) => rest);
  return { op: "updateTable", sheet: table.range.sheet, tableId: table.id, patch: { columns } };
}

/**
 * A copy of `filter` whose picks the transaction then measures in one pass:
 * the copy is fresh plain data that only Sheetwrite reaches.
 */
function owned_filter_copy(filter: ColumnFilter): ColumnFilter {
  const copy = cloneColumnFilter(filter);
  if (copy.kind === "values" && Array.isArray(copy.values)) markOwnedArray(copy.values);
  return copy;
}

/**
 * Patches that hide or show each listed row once. Rows that are not whole
 * numbers inside the sheet are skipped; heights are kept.
 */
export function rowVisibilityPatches(
  meta: Sheet,
  rows: readonly number[],
  hidden: boolean,
): DocumentOp[] {
  const patches: DocumentOp[] = [];
  for (const row of new Set(rows)) {
    if (!Number.isInteger(row) || row < 0 || row >= meta.rowCount) continue;

    patches.push({
      op: "setRowMeta",
      sheet: meta.id,
      row,
      meta: { height: meta.rowHeights?.get(row), hidden },
    });
  }
  return patches;
}

/** The patch that clears the view sort and filters of `meta`; null when it has neither. */
export function clearViewPatch(meta: Sheet): DocumentOp | null {
  if ((meta.sortKeys?.length ?? 0) === 0 && (meta.filters?.length ?? 0) === 0) return null;

  return { op: "setSheetMeta", sheet: meta.id, patch: { sortKeys: [], filters: [] } };
}

/**
 * The patch that turns the AutoFilter of `meta` on for `range` or, with
 * null, off. Either way it clears the column filters, as Excel's Data › Filter
 * does. Null when there is nothing to turn off.
 */
export function autoFilterPatch(meta: Sheet, range: Range | null): DocumentOp | null {
  if (range === null && !meta.autoFilter && (meta.filters?.length ?? 0) === 0) return null;

  return {
    op: "setSheetMeta",
    sheet: meta.id,
    patch: { autoFilter: range === null ? null : { range: cloneJsonValue(range) }, filters: [] },
  };
}

/**
 * The patch that sets the filters of `meta` to what they are, so the view
 * filters again: Excel's Reapply, after edits changed which rows match.
 */
export function reapplyFilterPatch(meta: Sheet): DocumentOp | null {
  if ((meta.filters?.length ?? 0) === 0) return null;

  return { op: "setSheetMeta", sheet: meta.id, patch: { filters: cloneJsonValue(meta.filters) } };
}
