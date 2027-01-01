import { beforeEach, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import {
  type DocumentOp,
  initSheetwrite,
  SheetwriteStore,
  type SheetwriteStoreOptions,
} from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { UnreadCells } from "../src/store/unread-cells.js";
import {
  requestTransactionReplayRollback,
  takeTransactionReplayRollback,
  transactionStorageRevision,
} from "../src/transaction-admission.js";
import type { InverseApplicationOptions } from "../src/transaction-inverses.js";
import type { CellValue, Range, RowData } from "../src/types.js";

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

function values(store: SheetwriteStore): RowData[] {
  const sheet = store.getWorkbook().sheets.find(({ id }) => id === "s");
  return Array.from({ length: sheet?.rowCount ?? 0 }, (_, row) =>
    Object.fromEntries(
      sheet!.columns.map(({ key }, col) => [key, store.getCell({ sheet: "s", row, col }).resolved]),
    ),
  );
}

function load_rows(store: SheetwriteStore, rows: RowData[]): void {
  const keys = store
    .getWorkbook()
    .sheets.find(({ id }) => id === "s")
    ?.columns.map(({ key }) => key);
  if (!keys) return;
  store.loadPage("s", { start: 0, columns: [{ start: 0, end: keys.length, keys }], rows });
}

/** Rows 17 to 32 aren't loaded. */
function partly_loaded_store(
  storage: "paged" | "dense",
  more: SheetwriteStoreOptions = {},
): SheetwriteStore {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
  const sheets = [
    { id: "s", name: "S", rowCount: ROWS, columns },
    { id: "other", name: "Other", rowCount: 4, columns },
  ];
  const store = new SheetwriteStore({ activeSheet: "s", sheets }, undefined, {
    storage,
    chunkRows: 16,
    ...more,
  });
  storeEngine(store)?.loads.awaitPages();
  load(store, 0, LOADED_ROWS);
  return store;
}

// The cells of a sheet with a data source don't count.
it("an edit that fills too many cells of a dense sheet leaves the unread ones unread", () => {
  const store = partly_loaded_store("dense", { snapshotResourceLimits: { maxFilledCells: 50 } });
  const before = cells(store);
  const added = [1, 2, 3].flatMap((row) =>
    [0, 1, 2].map((col): DocumentOp => ({
      op: "set",
      addr: { sheet: "s", row, col },
      value: { kind: "literal", value: -1 },
    })),
  );
  const outcome = store.applyTransaction({
    patches: [{ op: "addRows", sheet: "s", at: 1, count: 3 }, ...added],
  });
  expect(outcome).toMatchObject({
    status: "rejected",
    issues: [{ kind: "resource-limit", resource: "filled-cells" }],
  });
  expect(cells(store)).toEqual(before);
  store.dispose();
});

it("stored edits that stay are unsaved", () => {
  const store = partly_loaded_store("paged");
  const controller = controller_of(store);
  const replays = [3, 4].map((row) => {
    const stored: DocumentOp[] = [
      { op: "set", addr: { sheet: "s", row, col: 0 }, value: { kind: "literal", value: 7 } },
    ];
    const outcome = controller.applyRemoteOperations(requestTransactionReplayRollback(stored), {
      localReplay: true,
    });
    if (outcome.status !== "applied") throw new Error(JSON.stringify(outcome));
    return takeTransactionReplayRollback(outcome.transaction)!;
  });
  for (const replay of replays) {
    replay.commit();
    replay.dispose();
  }
  expect(store.getPagedStats("s").dirtyCells).toBe(2);
  store.dispose();
});

function controller_of(store: SheetwriteStore): DocumentController {
  return new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (own) => own,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });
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
  [
    "rows added at the end",
    [{ op: "addRows", sheet, at: ROWS, count: 3, atEnd: true }, clear(30, 0, 34, 2)],
  ],
  [
    "rows added twice",
    [
      { op: "addRows", sheet, at: 1, count: 3 },
      clear(33, 0, 34, 2),
      { op: "addRows", sheet, at: 2, count: 2 },
      clear(20, 0, 36, 0),
    ],
  ],
  ["rows removed above", [{ op: "removeRows", sheet, at: 1, count: 3 }, clear(20, 0, 24, 2)]],
  ["rows removed among them", [{ op: "removeRows", sheet, at: 18, count: 3 }, clear(17, 0, 20, 1)]],
  ["rows moved", [{ op: "moveRows", sheet, from: 2, count: 3, to: 20 }, clear(15, 0, 19, 2)]],
  [
    "columns added",
    [{ op: "addColumns", sheet, at: 1, columns: [column("x"), column("y")] }, clear(20, 3, 21, 4)],
  ],
  ["columns removed", [{ op: "removeColumns", sheet, at: 0, count: 1 }, clear(20, 0, 21, 0)]],
  ["columns moved", [{ op: "moveColumns", sheet, from: 0, count: 1, to: 2 }, clear(20, 0, 21, 0)]],
  [
    "cells moved",
    [
      { op: "moveCells", range: range(14, 0, 17, 0), to: { sheet, row: 4, col: 1 } },
      clear(4, 1, 7, 1),
    ],
  ],
  [
    "rows sorted",
    [
      {
        op: "permuteRows",
        range: range(14, 0, 17, 2),
        encoding: ROW_ORDER_ENCODING,
        order: encodeRowOrder(Uint32Array.of(3, 1, 2, 0)),
      },
      clear(14, 0, 14, 2),
    ],
  ],
  [
    "cells written and another sheet added",
    [
      clear(20, 0, 21, 0),
      {
        op: "addSheet",
        sheet: { id: "new", name: "New", order: 2, rowCount: 5, columns: [column("x")], cells: [] },
      },
      { op: "set", addr: { sheet: "new", row: 1, col: 0 }, value: { kind: "literal", value: 5 } },
      { op: "addRows", sheet, at: 1, count: 1 },
      clear(25, 1, 32, 1),
    ],
  ],
  [
    "cells written and the sheet removed",
    [{ op: "addRows", sheet, at: 1, count: 2 }, clear(25, 1, 33, 1), { op: "removeSheet", sheet }],
  ],
  [
    "rows added and a value typed",
    [
      { op: "addRows", sheet, at: 1, count: 3 },
      { op: "set", addr: { sheet, row: 34, col: 0 }, value: { kind: "literal", value: 5 } },
      { op: "set", addr: { sheet, row: 34, col: 1 }, value: { kind: "literal", value: 6 } },
    ],
  ],
];

const bold = { font: { bold: true } };
const other_edits: Array<[name: string, patches: DocumentOp[]]> = [
  ["a format", [{ op: "setRangeStyle", range: range(14, 0, 20, 2), style: bold }]],
  [
    "a cleared format",
    [{ op: "clearRange", range: range(14, 0, 20, 2), contents: false, style: true }],
  ],
  [
    "a format, then its rows move",
    [
      { op: "setRangeStyle", range: range(14, 0, 20, 2), style: bold },
      { op: "moveRows", sheet, from: 15, count: 3, to: 2 },
    ],
  ],
  [
    "cleared contents",
    [{ op: "clearRange", range: range(14, 0, 20, 2), contents: true, style: false }],
  ],
  ["a merge", [{ op: "addMerge", sheet, merge: { r0: 20, c0: 0, r1: 21, c1: 1 } }]],
  [
    "rows cleared and removed at the end",
    [clear(30, 0, 31, 2), { op: "removeRows", sheet, at: 30, count: 2, atEnd: true }],
  ],
  [
    "a column cleared and removed at the end",
    [clear(0, 2, 31, 2), { op: "removeColumns", sheet, at: 2, count: 1, atEnd: true }],
  ],
  [
    "a block over them",
    [
      {
        op: "setBlock",
        range: range(20, 0, 21, 1),
        block: { rowCount: 2, colCount: 2, values: [1, 2, 3, null] },
      },
    ],
  ],
  [
    "a cut, twice",
    [
      { op: "moveCells", range: range(14, 0, 17, 0), to: { sheet, row: 4, col: 1 } },
      { op: "moveCells", range: range(4, 1, 7, 1), to: { sheet, row: 20, col: 2 } },
    ],
  ],
];

/** What somebody does with moved rows, and what reaches the server. */
const moved_rows: Array<[name: string, moved: DocumentOp]> = [
  ["a move", { op: "moveRows", sheet, from: 1, count: 1, to: 29 }],
  [
    "a sort",
    {
      op: "permuteRows",
      range: range(10, 0, 29, 2),
      encoding: ROW_ORDER_ENCODING,
      order: encodeRowOrder(Uint32Array.from({ length: 20 }, (_, index) => 19 - index)),
    },
  ],
  ["a moved column", { op: "moveColumns", sheet, from: 0, count: 1, to: 2 }],
];

it("a rollback that leaves out the way back of a move stops instead of naming other cells", () => {
  const unread = new UnreadCells();
  const way_back: DocumentOp = { op: "removeRows", sheet, at: 1, count: 3 };
  unread.addStep([], [range(30, 0, 34, 2)]);
  unread.addStep([way_back], []);
  expect(() => unread.takeRest()).toThrow("left out an operation");

  expect(unread.takeBefore(way_back)).toEqual([range(30, 0, 34, 2)]);
  expect(unread.takeRest()).toEqual([]);
});

it("an edit that throws leaves the marks from before the stored edits in place", () => {
  const store = partly_loaded_store("paged");
  const type_into = (row: number): DocumentOp => ({
    op: "set",
    addr: { sheet, row, col: 0 },
    value: { kind: "literal", value: 1 },
  });
  const unread = new UnreadCells();
  unread.addStep([], [range(20, 0, 21, 0)]);
  unread.addStep([{ op: "removeRows", sheet, at: 1, count: 3 }], []);
  const throws: InverseApplicationOptions = { source: "remote", unread };
  const { unsaved } = storeEngine(store)!;
  store.applyTransaction({ patches: [type_into(3)] });

  unsaved.beginReplay();
  store.applyTransaction({ patches: [type_into(4)] });
  const patches: DocumentOp[] = [type_into(5), { op: "addRows", sheet, at: 8, count: 1 }];
  expect(() => store.applyTransaction({ patches }, throws)).toThrow("left out an operation");
  unsaved.endReplay(true);

  expect(store.getPagedStats(sheet).dirtyCells).toBe(1);
  store.dispose();
});

it("a stored edit isn't taken back when the host's store drops what the rollback says", () => {
  const store = partly_loaded_store("paged");
  const apply = store.applyTransaction.bind(store);
  const controller = controller_of(store);
  const patches = [clear(20, 0, 21, 0)];
  requestTransactionReplayRollback(patches);
  const outcome = controller.applyRemoteOperations(patches, { localReplay: true });
  if (outcome.status !== "applied") throw new Error(JSON.stringify(outcome));

  store.applyTransaction = (transaction) => apply(transaction, { source: "remote" });
  const { rollback } = takeTransactionReplayRollback(outcome.transaction)!;
  expect(rollback).toThrow("left cells loaded");
  store.dispose();
});

const edits_of_one_page: DocumentOp[] = [
  { op: "moveCells", range: range(0, 0, 2, 2), to: { sheet, row: 6, col: 0 } },
  {
    op: "permuteRows",
    range: range(0, 0, 3, 2),
    encoding: ROW_ORDER_ENCODING,
    order: encodeRowOrder(Uint32Array.of(3, 1, 0, 2)),
  },
  clear(1, 0, 4, 2),
  { op: "setRangeStyle", range: range(1, 0, 4, 2), style: bold },
];

it.each(edits_of_one_page)(
  "the undo of $op sends no blanks for rows that left the cache",
  (edit) => {
    const server = partly_loaded_store("dense");
    load(server, LOADED_ROWS, ROWS);
    // Room for the first 16 rows.
    const store = partly_loaded_store("paged", { cacheBytes: 700 });
    store.on("change", ({ transaction }) => {
      server.applyTransaction({ patches: transaction.patches }, { source: "remote" });
      store.acknowledgeOperations(transaction.patches, transactionStorageRevision(transaction));
    });
    const controller = controller_of(store);
    const rows = values(server);
    expect(controller.applyTransaction({ patches: [edit] }).status).toBe("applied");
    const edited = values(server);
    load(store, LOADED_ROWS, ROWS);
    expect(cells(store).slice(0, 6)).toEqual(
      Array.from({ length: 6 }, () => "unread unread unread"),
    );

    // An undo that needs the rows is refused until they are back.
    controller.undo();
    expect([rows, edited]).toContainEqual(values(server));
    if (controller.canUndo) {
      const bands = [{ start: 0, end: KEYS.length, keys: KEYS }];
      store.loadPage("s", { start: 0, columns: bands, rows: edited.slice(0, LOADED_ROWS) });
      controller.undo();
    }
    expect(values(server)).toEqual(rows);
    store.dispose();
    server.dispose();
  },
);

describe.each(["paged", "dense"] as const)("in a %s sheet with unread rows", (storage) => {
  it.each(stories)("%s: a refused edit leaves the same cells unread", (_name, patches) => {
    const store = partly_loaded_store(storage);
    const before = cells(store);
    const outcome = store.applyTransaction(
      { patches: [...patches, REFUSED] },
      { source: "remote" },
    );
    expect(outcome).toMatchObject({
      status: "rejected",
      issues: [{ kind: "invalid-operation", operationIndex: patches.length }],
    });
    expect(cells(store)).toEqual(before);

    load(store, LOADED_ROWS, ROWS);
    expect(cells(store)).toEqual(ALL_CELLS);
    store.dispose();
  });

  it.each(stories)(
    "%s: a stored edit taken back leaves the same cells unread",
    (_name, patches) => {
      const store = partly_loaded_store(storage);
      const before = cells(store);
      requestTransactionReplayRollback(patches);
      const outcome = controller_of(store).applyRemoteOperations(patches, { localReplay: true });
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
    },
  );

  it.each([...stories, ...other_edits])(
    "%s: pages that come after the edit show what the server has",
    (_name, patches) => {
      const server = partly_loaded_store("dense");
      load(server, LOADED_ROWS, ROWS);
      expect(server.applyTransaction({ patches }, { source: "remote" }).status).toBe("applied");
      const rows = values(server);

      for (const localReplay of [false, true]) {
        const store = partly_loaded_store(storage);
        const outcome = store.applyTransaction({ patches }, { source: "remote", localReplay });
        expect(outcome.status).toBe("applied");
        load_rows(store, rows);
        expect(values(store)).toEqual(rows);
        store.dispose();
      }
      server.dispose();
    },
  );

  it.each(
    moved_rows.flatMap(([name, moved]) =>
      [false, true].map((localReplay) => [name, localReplay, moved] as const),
    ),
  )(
    "after %s (replayed: %p), deleting unread rows and undoing it sends no blanks",
    (_name, localReplay, moved) => {
      const server = partly_loaded_store("dense");
      load(server, LOADED_ROWS, ROWS);
      server.applyTransaction({ patches: [moved] }, { source: "remote" });
      const rows = values(server);

      const store = partly_loaded_store(storage);
      const controller = controller_of(store);
      controller.applyRemoteOperations([moved], { localReplay });
      store.on("change", ({ source, transaction }) => {
        if (source !== "local") return;
        const made = server.applyTransaction(
          { patches: transaction.patches },
          { source: "remote" },
        );
        expect(made.status).toBe("applied");
      });
      const delete_rows = () =>
        controller.applyTransaction({ patches: [{ op: "removeRows", sheet, at: 19, count: 3 }] });

      expect(delete_rows().status).toBe("rejected");
      controller.undo();
      expect(values(server)).toEqual(rows);

      load_rows(store, rows);
      expect(delete_rows().status).toBe("applied");
      expect(values(server)).toHaveLength(ROWS - 3);
      controller.undo();
      expect(values(server)).toEqual(rows);
      expect(values(store)).toEqual(rows);
      store.dispose();
      server.dispose();
    },
  );

  it.each<DocumentOp>([
    { op: "removeRows", sheet, at: 30, count: 2, atEnd: true },
    { op: "removeColumns", sheet, at: 2, count: 1, atEnd: true },
    { op: "removeRows", sheet, at: 30, count: 2 },
    { op: "moveRows", sheet, from: 20, count: 1, to: 2 },
    { op: "moveCells", range: range(20, 0, 21, 0), to: { sheet, row: 2, col: 0 } },
    { op: "setRangeStyle", range: range(20, 0, 21, 0), style: bold },
    { op: "addMerge", sheet, merge: { r0: 20, c0: 0, r1: 21, c1: 0 } },
  ])("one's own $op $atEnd takes no cells that it doesn't know", (patch) => {
    const store = partly_loaded_store(storage);
    const before = cells(store);
    const sent: DocumentOp[] = [];
    store.on("change", ({ transaction }) => sent.push(...transaction.patches));
    const controller = controller_of(store);
    const outcome = controller.applyTransaction({ patches: [patch] });
    controller.undo();
    // A dense sheet has what it needs to move whole rows back.
    if (outcome.status === "rejected") expect(sent).toEqual([]);
    expect(cells(store)).toEqual(before);
    load(store, LOADED_ROWS, ROWS);
    expect(cells(store)).toEqual(ALL_CELLS);
    store.dispose();
  });

  it("a page brings the values of rows that were sorted together with a typed one", () => {
    const store = partly_loaded_store(storage);
    const typed: DocumentOp = {
      op: "set",
      addr: { sheet, row: 20, col: 0 },
      value: { kind: "literal", value: "typed" },
    };
    const sorted: DocumentOp = {
      op: "permuteRows",
      range: range(19, 0, 22, 2),
      encoding: ROW_ORDER_ENCODING,
      order: encodeRowOrder(Uint32Array.from([2, 0, 3, 1])),
    };
    const outcome = store.applyTransaction({ patches: [typed, sorted] }, { source: "remote" });
    expect(outcome.status).toBe("applied");

    const rows = Array.from({ length: ROWS }, (_, row) =>
      Object.fromEntries(
        KEYS.map((key, col) => [key, row === 22 && col === 0 ? "typed" : `${row} ${col}`]),
      ),
    );
    load_rows(store, rows);
    const first_column = [19, 20, 21, 22].map(
      (row) => store.getCell({ sheet, row, col: 0 }).resolved,
    );
    expect(first_column).toEqual(["19 0", "20 0", "21 0", "typed"]);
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

    const outcome = store.applyTransaction(
      { patches: [...patches, REFUSED] },
      { source: "remote" },
    );
    expect(outcome.status).toBe("rejected");
    const after = { cells: cells(store), unsaved: store.getPagedStats(sheet).dirtyCells };
    expect(after).toEqual(before);

    load(store, LOADED_ROWS, ROWS);
    const sum = -3 - 14 - 15 + 17 + 18;
    expect(store.getCell({ sheet, row: 0, col: 2 }).resolved).toBe(sum);
    store.dispose();
  });

  it.each(stories)("%s: stored edits are taken back around what was typed", (_name, patches) => {
    const store = partly_loaded_store(storage);
    const set = (row: number, col: number, value: CellValue): DocumentOp => ({
      op: "set",
      addr: { sheet, row, col },
      value,
    });
    const typed = [3, 14, 15].map((row) => set(row, 0, { kind: "literal", value: -row }));
    const reader = set(0, 2, { kind: "formula", src: "=SUM(A4,A15:A18)" });
    expect(store.applyTransaction({ patches: [...typed, reader] }).status).toBe("applied");
    const now = () => ({
      cells: cells(store),
      reader: store.getCell({ sheet, row: 0, col: 2 }),
      unsaved: store.getPagedStats(sheet).dirtyCells,
    });
    const before = now();

    const controller = controller_of(store);
    const over_typed = set(14, 0, { kind: "literal", value: 1 });
    const beside_typed = set(5, 0, { kind: "literal", value: 1 });
    const rollbacks = [[over_typed, beside_typed], patches].map((stored) => {
      const replay = requestTransactionReplayRollback(stored);
      const outcome = controller.applyRemoteOperations(replay, { localReplay: true });
      if (outcome.status !== "applied") throw new Error(JSON.stringify(outcome));
      return takeTransactionReplayRollback(outcome.transaction)!;
    });
    for (const rollback of rollbacks.reverse()) {
      rollback.rollback();
      rollback.dispose();
    }
    expect(now()).toEqual(before);

    const theirs = { patches: [set(5, 0, { kind: "literal", value: 500 })] };
    expect(store.applyTransaction(theirs, { source: "remote" }).status).toBe("applied");
    expect(store.getCell({ sheet, row: 5, col: 0 }).resolved).toBe(500);
    store.dispose();
  });
});
