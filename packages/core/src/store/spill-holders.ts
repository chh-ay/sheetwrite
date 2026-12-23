import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, SpillHolderChange } from "../types/document.js";

type SetSpillHolders = Extract<DocumentOp, { op: "setSpillHolders" }>;

const NUMBERS_PER_CHANGE = 4;

/**
 * The operations for the marks that the engine says an edit has to bring, so that everyone sees
 * the same spills: sheet handle, row, column, and 1 to set the mark or 0.
 */
export function spillHolderOperations(
  changes: Uint32Array,
  sheetOf: (handle: number) => SheetId | undefined,
): SetSpillHolders[] {
  const by_sheet = new Map<SheetId, SpillHolderChange[]>();
  for (let at = 0; at < changes.length; at += NUMBERS_PER_CHANGE) {
    const [handle, row, col, holds] = changes.subarray(at, at + NUMBERS_PER_CHANGE);
    const sheet = sheetOf(handle!);
    if (sheet === undefined) continue;

    const cells = by_sheet.get(sheet) ?? [];
    cells.push({ row: row!, col: col!, holds: holds === 1 });
    by_sheet.set(sheet, cells);
  }

  return [...by_sheet].map(([sheet, cells]) => ({ op: "setSpillHolders", sheet, cells }));
}
