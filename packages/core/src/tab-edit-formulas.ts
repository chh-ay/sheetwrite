// The formulas that an edit of the sheet tabs rewrites, for its undo.

import type { HistoryCells } from "./history-cells.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellAddress, SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { Store } from "./types/store.js";

/**
 * The operations that give the formulas that wait for a sheet called `name` back their text. The
 * sheet that gets the name connects them, and the opposite edit would leave another sheet's name
 * or `#REF!` in them. Without their styles, which someone else may have changed since.
 */
export function awaitingFormulaRestores(
  store: Store,
  name: string,
  cells: HistoryCells,
): DocumentOp[] {
  const engine = storeEngine(store);
  if (!engine) return [];

  const awaiting = engine.formulasAwaitingSheet(name);
  const by_sheet = new Map<SheetId, Omit<CellAddress, "sheet">[]>();
  for (let index = 0; index < awaiting.length; index += 3) {
    const sheet = engine.sheetIdOfHandle(awaiting[index]!);
    if (sheet === undefined) continue;

    const addresses = by_sheet.get(sheet) ?? [];
    addresses.push({ row: awaiting[index + 1]!, col: awaiting[index + 2]! });
    by_sheet.set(sheet, addresses);
  }

  return [...by_sheet].flatMap(([sheet, addresses]) =>
    cells.cells(sheet, addresses).map(({ op, addr, value }) => ({ op, addr, value })),
  );
}

/** The operations that give the formulas with a 3-D reference back their text. */
export function spanFormulaRestores(store: Store, cells: HistoryCells): DocumentOp[] {
  const engine = storeEngine(store);
  if (!engine) return [];

  return store
    .getWorkbook()
    .sheets.flatMap(({ id }) => cells.cells(id, engine.sheetSpanFormulaCells(id)));
}
