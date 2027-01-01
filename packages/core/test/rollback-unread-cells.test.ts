import { beforeEach, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { type DocumentOp, initSheetwrite, SheetwriteStore } from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { storeEngine } from "../src/store/engine-registry.js";
import {
  requestTransactionReplayRollback,
  takeTransactionReplayRollback,
} from "../src/transaction-admission.js";
import type { CellValue, Range } from "../src/types.js";

const ROWS = 32;
const LOADED_ROWS = 16;
const KEYS = ["a", "b", "c"];

// A story that stops the engine must not fail the ones after it.
beforeEach(async () => {
  await initSheetwrite();
});

function load(store: SheetwriteStore, start: number, end: number): void {
  store.loadPage("s", {
    start,
    columns: [{ start: 0, end: KEYS.length, keys: KEYS }],
    rows: Array.from({ length: end - start }, (_, index) =>
      Object.fromEntries(KEYS.map((key, col) => [key, (start + index + 1) * 10 ** col])),
    ),
  });
}

const ALL_CELLS = Array.from({ length: ROWS }, (_, row) =>
  KEYS.map((_key, col) => (row + 1) * 10 ** col).join(" "),
);

/** Rows 17 to 32 aren't loaded. */
function partly_loaded_store(storage: "paged" | "dense"): SheetwriteStore {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
  const sheets = [
    { id: "s", name: "S", rowCount: ROWS, columns },
    { id: "other", name: "Other", rowCount: 4, columns },
  ];
  const store = new SheetwriteStore(
    { activeSheet: "s", sheets },
    undefined,
    { storage, chunkRows: 16 },
  );
  storeEngine(store)?.loads.awaitPages();
  load(store, 0, LOADED_ROWS);
  return store;
}

function cells(store: SheetwriteStore): string[] {
  const sheet = store.getWorkbook().sheets.find(({ id }) => id === "s");
  if (!sheet) return [];
  return Array.from({ length: sheet.rowCount }, (_, row) =>
    sheet.columns
      .map((_column, col) => {
        const addr = { sheet: "s", row, col };
        const state = store.getCellLoadState(addr);
        return state === "unloaded" ? "unread" : String(store.getCell(addr).resolved);
      })
      .join(" "),
  );
}

const range = (r0: number, c0: number, r1: number, c1: number): Range => ({
  sheet: "s",
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});
const clear = (...corners: Parameters<typeof range>): DocumentOp => ({
  op: "clearRange",
  range: range(...corners),
});
const column = (key: string) => ({ key, header: key, width: 80 });
const REFUSED: DocumentOp = {
  op: "addColumns",
  sheet: "other",
  at: 1,
  atEnd: true,
  columns: [column("refused")],
};

const sheet = "s";
const stories: Array<[name: string, patches: DocumentOp[]]> = [
  ["rows added above", [{ op: "addRows", sheet, at: 1, count: 3 }, clear(30, 0, 34, 2)]],
  ["rows added among them", [{ op: "addRows", sheet, at: 20, count: 3 }, clear(18, 0, 24, 1)]],
  ["rows added at the end", [
    { op: "addRows", sheet, at: ROWS, count: 3, atEnd: true },
    clear(30, 0, 34, 2),
  ]],
  ["rows added twice", [
    { op: "addRows", sheet, at: 1, count: 3 },
    clear(33, 0, 34, 2),
    { op: "addRows", sheet, at: 2, count: 2 },
    clear(20, 0, 36, 0),
  ]],
  ["rows removed above", [{ op: "removeRows", sheet, at: 1, count: 3 }, clear(20, 0, 24, 2)]],
  ["rows removed among them", [{ op: "removeRows", sheet, at: 18, count: 3 }, clear(17, 0, 20, 1)]],
  ["rows moved", [{ op: "moveRows", sheet, from: 2, count: 3, to: 20 }, clear(15, 0, 19, 2)]],
  ["columns added", [
    { op: "addColumns", sheet, at: 1, columns: [column("x"), column("y")] },
    clear(20, 3, 21, 4),
  ]],
  ["columns removed", [{ op: "removeColumns", sheet, at: 0, count: 1 }, clear(20, 0, 21, 0)]],
  ["columns moved", [
    { op: "moveColumns", sheet, from: 0, count: 1, to: 2 },
    clear(20, 0, 21, 0),
  ]],
  ["cells moved", [
    { op: "moveCells", range: range(14, 0, 17, 0), to: { sheet, row: 4, col: 1 } },
    clear(4, 1, 7, 1),
  ]],
  ["rows sorted", [
    {
      op: "permuteRows",
      range: range(14, 0, 17, 2),
      encoding: ROW_ORDER_ENCODING,
      order: encodeRowOrder(Uint32Array.of(3, 1, 2, 0)),
    },
    clear(14, 0, 14, 2),
  ]],
  ["cells written and another sheet added", [
    clear(20, 0, 21, 0),
    {
      op: "addSheet",
      sheet: { id: "new", name: "New", order: 2, rowCount: 5, columns: [column("x")], cells: [] },
    },
    { op: "set", addr: { sheet: "new", row: 1, col: 0 }, value: { kind: "literal", value: 5 } },
    { op: "addRows", sheet, at: 1, count: 1 },
    clear(25, 1, 32, 1),
  ]],
  ["cells written and the sheet removed", [
    { op: "addRows", sheet, at: 1, count: 2 },
    clear(25, 1, 33, 1),
    { op: "removeSheet", sheet },
  ]],
  ["rows added and a value typed", [
    { op: "addRows", sheet, at: 1, count: 3 },
    { op: "set", addr: { sheet, row: 34, col: 0 }, value: { kind: "literal", value: 5 } },
    { op: "set", addr: { sheet, row: 34, col: 1 }, value: { kind: "literal", value: 6 } },
  ]],
];

describe.each(["paged", "dense"] as const)("in a %s sheet with unread rows", (storage) => {
  it.each(stories)("%s: a refused edit leaves the same cells unread", (_name, patches) => {
    const store = partly_loaded_store(storage);
    const before = cells(store);
    const outcome = store.applyTransaction({ patches: [...patches, REFUSED] }, { source: "remote" });
    expect(outcome).toMatchObject({
      status: "rejected",
      issues: [{ kind: "invalid-operation", operationIndex: patches.length }],
    });
    expect(cells(store)).toEqual(before);

    load(store, LOADED_ROWS, ROWS);
    expect(cells(store)).toEqual(ALL_CELLS);
    store.dispose();
  });

  it.each(stories)("%s: a stored edit taken back leaves the same cells unread", (_name, patches) => {
    const store = partly_loaded_store(storage);
    const before = cells(store);
    const controller = new DocumentController({
      store,
      readOnly: () => false,
      epoch: () => 0,
      materializeVirtualColumns: (own) => own,
      onMutationRejected: () => {},
      onHistoryApplied: () => {},
    });
    requestTransactionReplayRollback(patches);
    const outcome = controller.applyRemoteOperations(patches, { localReplay: true });
    if (outcome.status !== "applied") throw new Error(JSON.stringify(outcome));
    const theirs = partly_loaded_store(storage);
    theirs.applyTransaction({ patches }, { source: "remote" });
    expect(cells(store)).toEqual(cells(theirs));
    theirs.dispose();
    takeTransactionReplayRollback(outcome.transaction)!.rollback();
    expect(cells(store)).toEqual(before);

    load(store, LOADED_ROWS, ROWS);
    expect(cells(store)).toEqual(ALL_CELLS);
    store.dispose();
  });

  it.each(stories)("%s: what was typed beside them is kept and still unsaved", (_name, patches) => {
    const store = partly_loaded_store(storage);
    const set = (row: number, col: number, value: CellValue): DocumentOp => ({
      op: "set",
      addr: { sheet, row, col },
      value,
    });
    const typed = [3, 14, 15].map((row) => set(row, 0, { kind: "literal", value: -row }));
    const reader = set(0, 2, { kind: "formula", src: "=SUM(A4,A15:A18)" });
    expect(store.applyTransaction({ patches: [...typed, reader] }).status).toBe("applied");
    const before = { cells: cells(store), unsaved: store.getPagedStats(sheet).dirtyCells };
    if (storage === "paged") expect(before.unsaved).toBe(4);

    const outcome = store.applyTransaction({ patches: [...patches, REFUSED] }, { source: "remote" });
    expect(outcome.status).toBe("rejected");
    const after = { cells: cells(store), unsaved: store.getPagedStats(sheet).dirtyCells };
    expect(after).toEqual(before);

    load(store, LOADED_ROWS, ROWS);
    const sum = -3 - 14 - 15 + 17 + 18;
    expect(store.getCell({ sheet, row: 0, col: 2 }).resolved).toBe(sum);
    store.dispose();
  });
});
