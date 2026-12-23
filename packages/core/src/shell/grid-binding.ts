// Everything here goes through the public `Grid` contract — never `Store`
// internals, never private grid DOM.

import { parseCellEntry } from "../cell-input.js";
import { isGeneralCode } from "../number-format-kind.js";
import type { CellInputSnapshot, Grid } from "../types/grid.js";

/**
 * Commit raw formula-bar text to the cell a snapshot was captured for. The
 * snapshot's data address (not the current selection) is the target, so a
 * selection change during editing can never retarget the write. Flows through
 * the grid's undoable commit path and read-only policy. A General cell gets
 * the format Excel gives the entry.
 */
export function commitCellInput(grid: Grid, snapshot: CellInputSnapshot, raw: string): void {
  const style = grid.store.getCell(snapshot.address).style;
  const { value, numberFormat: number_format } = parseCellEntry(
    raw,
    snapshot.numberFormat,
    snapshot.numberLocale,
  );
  const general = isGeneralCode(snapshot.numberFormat);
  grid.applyTransaction({
    patches: [
      number_format !== undefined && general
        ? {
            op: "set",
            addr: snapshot.address,
            value,
            style: { ...style, numberFormat: number_format },
          }
        : { op: "set", addr: snapshot.address, value },
    ],
  });
}
