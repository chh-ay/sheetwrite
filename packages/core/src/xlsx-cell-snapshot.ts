import { cellErrorCode, LOADING_VALUE } from "./cell-error.js";
import { engineFailure } from "./engine.js";
import { CheckedSnapshot } from "./snapshot-check.js";
import { SheetwriteStore } from "./store.js";
import { storeEngine } from "./store/engine-registry.js";
import type { SheetSnapshot, SnapshotCell, WorkbookSnapshot } from "./types/document.js";
import type { SnapshotCells } from "./xlsx-cells.js";

/**
 * The sheets of `snapshot` with their cells, out of a store that lives only for this call. A sheet
 * can be larger than before, because the store makes room for its spills. What the
 * snapshot keeps of the file itself stays out of it: that is checked against the cells, which
 * aren't there yet.
 */
export function snapshotCells(snapshot: WorkbookSnapshot, cells: SnapshotCells): SheetSnapshot[] {
  const { xlsxSource: _source, ...workbook } = snapshot.workbook;
  const sheets = snapshot.sheets.map(formula_sheet);
  const checked = new CheckedSnapshot({ ...snapshot, workbook, sheets }, 0, cells);
  const store = SheetwriteStore.fromSnapshot(checked, { storage: "paged" });
  try {
    const { sheets } = store.exportSnapshot();
    save_loop_results(store, sheets);
    return sheets;
  } catch (error) {
    // After a trap the store can't be freed, so the engine has to stop before `dispose`.
    throw engineFailure(error);
  } finally {
    store.dispose();
  }
}

/** What cells and formulas need of a sheet. The rest isn't checked yet, so a store could refuse it. */
function formula_sheet(sheet: SheetSnapshot): SheetSnapshot {
  const { id, name, order, kind, dashboard, rowCount: row_count, columns, tables } = sheet;
  return {
    id,
    name,
    order,
    ...(kind === undefined ? {} : { kind }),
    ...(dashboard === undefined ? {} : { dashboard }),
    rowCount: row_count,
    columns,
    ...(tables === undefined ? {} : { tables }),
    cells: [],
  };
}

/**
 * Circular formulas don't calculate, so they and the formulas that read one only have the results
 * that the file saved.
 */
function save_loop_results(store: SheetwriteStore, sheets: readonly SheetSnapshot[]): void {
  if (store.circularReferences().length === 0) return;

  const ids = sheets.map(({ id }) => id);
  const keeps_result = storeEngine(store)?.alwaysCalculatedCells(ids);
  for (const { id: sheet, cells: blocks } of sheets) {
    const pairs = keeps_result?.get(sheet) ?? [];
    const kept = new Set<string>();
    for (let at = 0; at < pairs.length; at += 2) kept.add(`${pairs[at]}:${pairs[at + 1]}`);

    for (const { startRow: start_row, startCol: start_col, cells } of blocks) {
      for (const cell of cells) {
        const row = start_row + cell.rowOffset;
        const col = start_col + cell.colOffset;
        if (cell.value.kind !== "formula" || !kept.has(`${row}:${col}`)) continue;

        const { resolved } = store.getCell({ sheet, row, col });
        if (resolved !== null && resolved !== LOADING_VALUE) cell.saved = saved_value(resolved);
      }
    }
  }
}

function saved_value(shown: string | number | boolean): NonNullable<SnapshotCell["saved"]> {
  const error = typeof shown === "string" ? cellErrorCode(shown) : null;
  return error === null ? { kind: "literal", value: shown } : { kind: "error", error };
}
