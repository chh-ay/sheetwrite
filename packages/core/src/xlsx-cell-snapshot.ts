import { cellErrorCode } from "./cell-error.js";
import { CheckedSnapshot } from "./snapshot-check.js";
import { SheetwriteStore } from "./store.js";
import type { CellBlock, SheetSnapshot, SnapshotCell, WorkbookSnapshot } from "./types/document.js";
import type { SnapshotCells } from "./xlsx-cells.js";

/**
 * The cells of each sheet of `snapshot`, out of a store that lives only for this call. What the
 * snapshot keeps of the file itself stays out of it: that is checked against the cells, which
 * aren't there yet.
 */
export function snapshotCells(snapshot: WorkbookSnapshot, cells: SnapshotCells): CellBlock[][] {
  const { xlsxSource: _source, ...workbook } = snapshot.workbook;
  const sheets = snapshot.sheets.map(formula_sheet);
  const checked = new CheckedSnapshot({ ...snapshot, workbook, sheets }, 0, cells);
  const store = SheetwriteStore.fromSnapshot(checked, { storage: "paged" });
  try {
    const { sheets } = store.exportSnapshot();
    // Circular formulas, and those that read one, only have the results that the file saved.
    if (store.circularReferences().length > 0) save_results(store, sheets);
    return sheets.map((sheet) => sheet.cells);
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

function save_results(store: SheetwriteStore, sheets: readonly SheetSnapshot[]): void {
  for (const { id: sheet, cells: blocks } of sheets) {
    for (const { startRow: start_row, startCol: start_col, cells } of blocks) {
      for (const cell of cells) {
        if (cell.value.kind !== "formula") continue;

        const at = { sheet, row: start_row + cell.rowOffset, col: start_col + cell.colOffset };
        const { resolved } = store.getCell(at);
        if (resolved !== null) cell.saved = saved_value(resolved);
      }
    }
  }
}

function saved_value(shown: string | number | boolean): NonNullable<SnapshotCell["saved"]> {
  const error = typeof shown === "string" ? cellErrorCode(shown) : null;
  return error === null ? { kind: "literal", value: shown } : { kind: "error", error };
}
