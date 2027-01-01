import { buildOnLentEngine } from "./engine.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { SnapshotCells } from "./xlsx-cells.js";

/**
 * Puts the cells of the file into `snapshot`, which has none. The engine puts them into a store
 * first, because only there formulas find the names and tables they use. Tables and names come
 * from there too: a header cell can have given its column another name.
 */
export async function addSnapshotCells(
  snapshot: WorkbookSnapshot,
  cells: SnapshotCells,
): Promise<void> {
  const { snapshotCells: snapshot_cells } = await import("./xlsx-cell-snapshot.js");
  const filled = buildOnLentEngine(cells.cells.engine, () => snapshot_cells(snapshot, cells));
  const { namedRanges: names } = filled.workbook;
  if (names) snapshot.workbook.namedRanges = names;
  for (const [index, sheet] of snapshot.sheets.entries()) {
    const own = filled.sheets[index];
    const { cells: blocks = [], rowCount: row_count = 0, columns = [], tables } = own ?? {};
    sheet.cells = blocks;
    if (tables) sheet.tables = tables;
    sheet.rowCount = Math.max(sheet.rowCount, row_count);
    sheet.columns.push(...columns.slice(sheet.columns.length));
  }
}
