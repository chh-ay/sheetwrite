// A table and merged cells on the same cells, which Excel doesn't have: the table stays.
import { expect, test } from "bun:test";

import { type DocumentOp, initSheetwrite, SheetwriteStore } from "../src/index.js";
import { LostMerges } from "../src/lost-merges.js";
import { area, openDocument } from "./full-document.js";

await initSheetwrite();

const ADD_TABLE: DocumentOp = {
  op: "addTable",
  table: {
    id: "sales",
    name: "Sales",
    range: area("a", 3, 1, 6, 2),
    headerRow: true,
    totalsRow: false,
    columns: [
      { id: "item", name: "Item" },
      { id: "qty", name: "Qty" },
    ],
  },
};
const merge = (r0: number, c0: number, r1: number, c1: number): DocumentOp => ({
  op: "addMerge",
  sheet: "a",
  merge: { r0, c0, r1, c1 },
});
const ON_TABLE = merge(4, 1, 5, 1);
const IN_ROW_11 = merge(10, 1, 10, 2);
const ROW_11_INTO_TABLE: DocumentOp = { op: "moveRows", sheet: "a", from: 10, count: 1, to: 5 };

const shown = (store: SheetwriteStore) => {
  const sheet = store.getWorkbook().sheets.find(({ id }) => id === "a");
  return { tables: sheet?.tables?.map(({ range }) => range), merges: [...(sheet?.merges ?? [])] };
};

test.each([
  ["a table over their merge", [], [ON_TABLE], [ADD_TABLE], true],
  ["a merge on their table", [], [ADD_TABLE], [ON_TABLE], false],
  ["a moved row with a merge", [IN_ROW_11], [ADD_TABLE], [ROW_11_INTO_TABLE], true],
])("%s: both people end with the table alone", (_name, before, mine, theirs, is_told) => {
  const [me, them] = [openDocument(), openDocument()];
  for (const { controller } of [me, them]) {
    if (before.length > 0) controller.applyRemoteOperations(before);
  }
  expect(me.controller.commit(mine, "api").status).toBe("applied");
  expect(them.controller.commit(theirs, "api").status).toBe("applied");
  const messages: string[] = [];
  const lost = new LostMerges((message) => messages.push(message));

  const here = lost.watch(me.store, theirs, false, () =>
    me.controller.applyRemoteOperations(theirs),
  );
  const there = them.controller.applyRemoteOperations(mine);

  expect([here.status, there.status]).toEqual(["applied", "applied"]);
  for (const { store } of [me, them]) {
    expect(shown(store)).toMatchObject({ tables: [{ sheet: "a" }], merges: [] });
  }
  expect(messages.length).toBe(is_told ? 1 : 0);
});

test("an own merge that waited and finds a table is reported once", () => {
  const { controller, store } = openDocument();
  controller.applyRemoteOperations([ADD_TABLE]);
  const messages: string[] = [];
  const lost = new LostMerges((message) => messages.push(message));

  for (let replay = 0; replay < 2; replay++) {
    lost.watch(store, [ON_TABLE], true, () => controller.applyRemoteOperations([ON_TABLE]));
  }

  expect(messages).toEqual([expect.stringContaining("Cells in a table can't be merged.")]);
});

const ABOVE_TABLE = merge(0, 1, 1, 1);
const ROW_11_INTO_MERGE: DocumentOp = { op: "moveRows", sheet: "a", from: 10, count: 1, to: 1 };
const ROW_ABOVE: DocumentOp = { op: "addRows", sheet: "a", at: 0, count: 1 };
const SPLIT: DocumentOp = { ...ABOVE_TABLE, op: "removeMerge" } as DocumentOp;

test.each([
  ["someone's row splits a merge above a table", [ADD_TABLE, ABOVE_TABLE], [ROW_11_INTO_MERGE], 0],
  ["an own merge moves down", [], [ABOVE_TABLE, ROW_ABOVE], 1],
  ["an own merge is split again", [], [ABOVE_TABLE, SPLIT], 0],
])("no message about a table when %s", (_name, before, edit, merges_left) => {
  const { controller, store } = openDocument();
  if (before.length > 0) controller.applyRemoteOperations(before);
  const messages: string[] = [];
  const lost = new LostMerges((message) => messages.push(message));

  lost.watch(store, edit, before.length === 0, () => controller.applyRemoteOperations(edit));

  expect(shown(store).merges.length).toBe(merges_left);
  expect(messages).toEqual([]);
});

test.each([
  ["merge cells of a table", ADD_TABLE, ON_TABLE, "Cells in a table can't be merged."],
  ["put a table on merged cells", ON_TABLE, ADD_TABLE, "A table can't be here"],
])("a person can't %s, and reads why", (_name, first, refused, reason) => {
  const { controller, store } = openDocument();
  controller.commit([first], "api");
  const before = shown(store);

  const outcome = controller.commit([refused], "api");

  expect(outcome).toMatchObject({
    status: "rejected",
    issues: [{ message: expect.stringContaining(reason) }],
  });
  expect(shown(store)).toEqual(before);
});

test("an undo that brings a table back onto someone else's merge takes the merge away", () => {
  const { controller, store } = openDocument();
  controller.commit([ADD_TABLE], "api");
  const before = shown(store);
  controller.commit([{ op: "removeTable", sheet: "a", tableId: "sales" }], "api");
  controller.applyRemoteOperations([ON_TABLE]);

  controller.undo();

  expect(shown(store)).toEqual(before);
});

test("a workbook that is built with both opens without the merge", () => {
  const { store } = openDocument();
  store.applyTransaction({ patches: [ADD_TABLE] });
  const workbook = structuredClone({ ...store.getWorkbook(), sheets: [] });
  const [sheet] = store.getWorkbook().sheets;
  const opened = new SheetwriteStore({
    ...workbook,
    sheets: [
      {
        id: sheet!.id,
        name: sheet!.name,
        rowCount: sheet!.rowCount,
        columns: sheet!.columns,
        tables: sheet!.tables,
        merges: [{ r0: 4, c0: 1, r1: 5, c1: 1 }],
      },
    ],
    activeSheet: sheet!.id,
  });

  expect(shown(opened)).toMatchObject({ tables: [{ sheet: "a" }], merges: [] });
  opened.dispose();
});
