import { beforeEach, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { type DocumentOp, initSheetwrite, SheetwriteStore } from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { storeEngine } from "../src/store/engine-registry.js";
import {
  requestTransactionReplayRollback,
  takeTransactionReplayRollback,
} from "../src/transaction-admission.js";
import type { Range } from "../src/types.js";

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
  const store = new SheetwriteStore(
    { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }] },
    undefined,
    { storage, chunkRows: 16 },
  );
  storeEngine(store)?.loads.awaitPages();
  load(store, 0, LOADED_ROWS);
  return store;
}

function cells(store: SheetwriteStore): string[] {
  const sheet = store.getWorkbook().sheets[0]!;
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
  sheet: "s",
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
    takeTransactionReplayRollback(outcome.transaction)!.rollback();
    expect(cells(store)).toEqual(before);

    load(store, LOADED_ROWS, ROWS);
    expect(cells(store)).toEqual(ALL_CELLS);
    store.dispose();
  });
});
