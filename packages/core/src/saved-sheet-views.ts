import type { SheetId } from "./types/coordinates.js";
import type { SheetSplit } from "./types/document.js";

/** A cell as a sheet row and column, as `Sheet.activeCell` holds it. */
interface SheetCell {
  readonly row: number;
  readonly col: number;
}

/**
 * What a grid saves of its view of one sheet: the active cell, the zoom once
 * the sheet was zoomed in the grid, and the split once it was split or
 * unsplit there (null: removed).
 */
export interface SavedSheetView {
  readonly activeCell?: SheetCell;
  readonly zoom?: number;
  readonly split?: SheetSplit | null;
}

/** Keyed by grid; a store or a snapshot passed where a grid may be finds nothing. */
const readers = new WeakMap<object, () => ReadonlyMap<SheetId, SavedSheetView>>();

/**
 * Let a grid report its view of each sheet it has shown. It is view state,
 * kept out of the document, as in Excel: exports and saved snapshots read it
 * here, and no undo step records it.
 */
export function registerSheetViews(
  grid: object,
  read: () => ReadonlyMap<SheetId, SavedSheetView>,
): void {
  readers.set(grid, read);
}

/**
 * `sheets` with the active cell, zoom and split `source` has now on each
 * sheet it has shown, as Excel saves each sheet's view, when `source` is a
 * grid. Sheets the grid never showed keep the view they were loaded with; a
 * zoom of 100 % is saved as none.
 */
export function withSheetViews<
  T extends { readonly id: SheetId; activeCell?: SheetCell; zoom?: number; split?: SheetSplit },
>(source: object, sheets: T[]): T[] {
  const views = readers.get(source)?.();
  if (!views || views.size === 0) return sheets;

  return sheets.map((sheet) => {
    const view = views.get(sheet.id);
    if (!view) return sheet;
    const saved: T = { ...sheet };
    if (view.activeCell) saved.activeCell = { row: view.activeCell.row, col: view.activeCell.col };
    if (view.zoom === 1) delete saved.zoom;
    else if (view.zoom !== undefined) saved.zoom = view.zoom;
    if (view.split === null) delete saved.split;
    else if (view.split) saved.split = structuredClone(view.split);
    return saved;
  });
}
