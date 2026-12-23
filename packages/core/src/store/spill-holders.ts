import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, SpillHolder, SpillHolderChange } from "../types/document.js";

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

const mark_key = (sheet: SheetId, { row, col }: SpillHolder): string => `${row}:${col}:${sheet}`;

/**
 * Someone else's operations without the marks for cells that an edit in `pending`, which the server
 * doesn't have yet, marks too. The server will put that edit last, so its marks are the ones that
 * stay. A mark follows from the formulas, so it never makes two edits conflict.
 */
export function withoutPendingMarks(
  operations: readonly DocumentOp[],
  pending: readonly { readonly operations: readonly DocumentOp[] }[],
): readonly DocumentOp[] {
  if (!operations.some(({ op }) => op === "setSpillHolders")) return operations;

  const marked = new Set<string>();
  for (const operation of pending.flatMap((edit) => edit.operations)) {
    if (operation.op !== "setSpillHolders") continue;
    for (const cell of operation.cells) marked.add(mark_key(operation.sheet, cell));
  }
  if (marked.size === 0) return operations;

  return operations.map((operation) => {
    if (operation.op !== "setSpillHolders") return operation;

    const { sheet, cells } = operation;
    return { ...operation, cells: cells.filter((cell) => !marked.has(mark_key(sheet, cell))) };
  });
}
