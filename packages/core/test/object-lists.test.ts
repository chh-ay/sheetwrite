import { afterEach, beforeAll, expect, test } from "bun:test";

import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp, Sheet } from "../src/types/document.js";
import { at, column } from "./full-document.js";

beforeAll(async () => {
  await initSheetwrite();
});

let store: SheetwriteStore;
afterEach(() => store.dispose());

function open(lists: Partial<Sheet>): (...operations: DocumentOp[]) => Sheet {
  const columns = [column("a"), column("b")];
  store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [{ id: "a", name: "One", rowCount: 20, columns, ...lists }],
  });

  return (...operations) => {
    store.applyTransaction({ patches: operations });

    return store.getWorkbook().sheets[0]!;
  };
}

test("a note is found after rows moved it twice and nobody read the notes in between", () => {
  const edit = open({
    notes: [
      { addr: at("a", 3, 0), text: "first" },
      { addr: at("a", 5, 0), text: "second" },
    ],
  });

  edit({ op: "addRows", sheet: "a", at: 0, count: 1 });
  edit({ op: "addRows", sheet: "a", at: 5, count: 2 });
  const { notes } = edit({ op: "setNote", addr: at("a", 4, 0), text: null });

  expect(notes).toEqual([{ addr: at("a", 8, 0), text: "second" }]);
});

test("removing the mark of a cell removes both, when two came to be on it", () => {
  const cell = { row: 2, col: 0 };
  const edit = open({ spillHolders: [cell, cell] });

  const sheet = edit({ op: "setSpillHolders", sheet: "a", cells: [{ ...cell, holds: false }] });
  expect(sheet.spillHolders).toEqual([]);

  // The engine's own list, read again after an edit.
  const moved = edit({ op: "addRows", sheet: "a", at: 0, count: 1 });
  expect(moved.spillHolders).toEqual([]);
});
