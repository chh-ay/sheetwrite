import { CheckedSnapshot } from "./snapshot-check.js";
import { SheetwriteStore } from "./store.js";
import type { CellBlock, SheetSnapshot, WorkbookSnapshot } from "./types/document.js";
import type { SnapshotCells } from "./xlsx-cells.js";

/**
 * The cells of each sheet of `snapshot`, out of a store that lives only for this call. What the
 * snapshot keeps of the file itself stays out of it: that is checked against the cells, which
 * aren't there yet.
 */
export function snapshotCells(snapshot: WorkbookSnapshot, cells: SnapshotCells): CellBlock[][] {
  const { xlsxSource: _source, ...workbook } = snapshot.workbook;
  const checked = new CheckedSnapshot({ ...snapshot, workbook }, 0, cells);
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

function save_results(store: SheetwriteStore, sheets: readonly SheetSnapshot[]): void {
  for (const sheet of sheets) {
    for (const cell of sheet.cells.flatMap((block) => block.cells)) {
      if (cell.value.kind !== "formula") continue;
      const at = { sheet: sheet.id, row: cell.rowOffset, col: cell.colOffset };
      const { resolved } = store.getCell(at);
      if (typeof resolved === "number") cell.saved = { kind: "literal", value: resolved };
    }
  }
}
