import { buildOnLentEngine } from "./engine.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { SnapshotCells } from "./xlsx-cells.js";

/**
 * Puts the cells of the file into `snapshot`, which has none. The engine puts them into a store
 * first, because only there formulas find the names and tables they use.
 */
export async function addSnapshotCells(
  snapshot: WorkbookSnapshot,
  cells: SnapshotCells,
): Promise<void> {
  const { snapshotCells: snapshot_cells } = await import("./xlsx-cell-snapshot.js");
  const filled = buildOnLentEngine(cells.cells.engine, () => snapshot_cells(snapshot, cells));
  for (const [index, sheet] of snapshot.sheets.entries()) {
    const { cells: blocks = [], rowCount: row_count = 0, columns = [] } = filled[index] ?? {};
    sheet.cells = blocks;
    sheet.rowCount = Math.max(sheet.rowCount, row_count);
    sheet.columns.push(...columns.slice(sheet.columns.length));
  }
}
