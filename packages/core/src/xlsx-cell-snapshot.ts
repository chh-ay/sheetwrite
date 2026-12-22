import { CheckedSnapshot } from "./snapshot-check.js";
import { SheetwriteStore } from "./store.js";
import type { CellBlock, WorkbookSnapshot } from "./types/document.js";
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
    return store.exportSnapshot().sheets.map((sheet) => sheet.cells);
  } finally {
    store.dispose();
  }
}
