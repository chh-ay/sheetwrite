import { afterEach, beforeAll, beforeEach, describe, expect, it, jest } from "bun:test";

import {
  createGrid,
  type DataSource,
  type DataSourcePage,
  type DocumentOp,
  initSheetwrite,
  SheetwriteStore,
} from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { SyncCoordinator, type SyncCoordinatorOptions } from "../src/sync.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { PendingCommit, PersistenceAdapter, Range, Workbook } from "../src/types.js";

const KEYS = ["a", "b"];
const SMALL = 12;
/** From this row on, the test's source never answers. */
const NEVER_BROUGHT = 900;

const cleanups: Array<() => void> = [];
const pending = new Map<number, FrameRequestCallback>();

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  cleanups.push(installCanvasTestStubs());
  const { requestAnimationFrame: request, cancelAnimationFrame: cancel } = globalThis;
  let next = 0;
  globalThis.requestAnimationFrame = (callback) => {
    pending.set(++next, callback);
    return next;
  };
  globalThis.cancelAnimationFrame = (id) => pending.delete(id);

  cleanups.push(() => {
    pending.clear();
    globalThis.requestAnimationFrame = request;
    globalThis.cancelAnimationFrame = cancel;
  });
});

afterEach(() => {
  for (const cleanup of cleanups.splice(0).reverse()) cleanup();
  document.body.replaceChildren();
});

async function settle(): Promise<void> {
  for (let turn = 0; turn < 60; turn += 1) await Promise.resolve();
  while (pending.size > 0) {
    const callbacks = [...pending.values()];
    pending.clear();
    for (const callback of callbacks) callback(performance.now());
  }
}

function workbook(row_count: number): Workbook {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80, type: "general" as const }));
  return { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: row_count, columns }] };
}

function range(r0: number, c0: number, r1: number, c1: number): Range {
  return { sheet: "s", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

function rows_from(start: number, end: number): DataSourcePage["rows"] {
  return Array.from({ length: end - start }, (_, offset) => ({
    a: start + offset,
    b: 100 + start + offset,
  }));
}

function shown_cells(store: SheetwriteStore) {
  return Array.from({ length: SMALL }, (_, row) =>
    KEYS.map((_key, col) => {
      const { resolved, style } = store.getCell({ sheet: "s", row, col });
      return { value: resolved, is_bold: style?.bold === true };
    }),
  );
}

/** Opens a grid after a reload that left `operations` in the storage, each in its own commit. */
function reopen(
  operations: readonly DocumentOp[],
  {
    mode = "paged",
    rowCount: row_count = SMALL,
    serverVersion: server_version = 1,
    initialConnection: connection = "online",
    rowsOnceSent: rows_once_sent,
  }: {
    mode?: "paged" | "dense";
    rowCount?: number;
    serverVersion?: number;
    initialConnection?: "online" | "offline";
    /** What the server has when it got the edits. Confirmations then wait for `confirm`. */
    rowsOnceSent?: DataSourcePage["rows"];
  } = {},
) {
  let stored = operations.map((operation, index): PendingCommit => ({
    documentId: "d",
    baseVersion: 1 + index,
    clientMutationId: `m${index + 1}`,
    operations: [operation],
  }));
  const storage: NonNullable<SyncCoordinatorOptions["pendingStorage"]> = {
    load: () => Promise.resolve(structuredClone(stored)),
    put: () => Promise.resolve(),
    remove: (_document, id) => {
      stored = stored.filter(
        ({ clientMutationId: client_mutation_id }) => client_mutation_id !== id,
      );
      return Promise.resolve();
    },
    replace: () => Promise.resolve(),
  };

  let asked_rows = 0;
  let answers: Array<() => void> = [];
  const datasource: DataSource = {
    capabilities: { columns: "windowed" },
    getRows: ({ start, end, columns }) => {
      asked_rows += end - start;
      const { promise, resolve } = Promise.withResolvers<DataSourcePage>();
      const keys = new Set(columns.flatMap((band) => band.keys));
      if (start < NEVER_BROUGHT)
        answers.push(() => {
          const all = sent.length > 0 ? rows_once_sent?.slice(start, end) : undefined;
          const rows = (all ?? rows_from(start, end)).map((row) =>
            Object.fromEntries(Object.entries(row).filter(([key]) => keys.has(key))),
          ) as DataSourcePage["rows"];
          resolve({ start, columns, rows });
        });
      return promise;
    },
  };

  const sent: string[] = [];
  const { promise: confirmed, resolve: confirm } = Promise.withResolvers<void>();
  if (!rows_once_sent) confirm();
  let version = server_version;
  const adapter: PersistenceAdapter = {
    load: () => Promise.reject(new Error("not used")),
    commit: async ({ baseVersion: base_version, clientMutationId: client_mutation_id }) => {
      sent.push(client_mutation_id);
      if (base_version < version) {
        const known = { version: base_version + 1, clientMutationId: client_mutation_id };
        return { status: "duplicate", ...known };
      }
      version += 1;
      const answer = { status: "applied", version, clientMutationId: client_mutation_id } as const;
      await confirmed;
      return answer;
    },
  };

  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 600 }, clientHeight: { value: 900 } });
  document.body.appendChild(host);
  const grid = createGrid(host, {
    workbook: workbook(row_count),
    datasource,
    datasourceStorage: { mode, chunkRows: 16 },
  });
  const { store } = grid;
  if (!(store instanceof SheetwriteStore)) throw new Error("the grid made another store");
  const sync = new SyncCoordinator(grid, adapter, {
    documentId: "d",
    serverVersion: server_version,
    initialConnection: connection,
    pendingStorage: storage,
  });
  const not_shown: string[] = [];
  sync.on((event) => {
    if (event.type === "restored") not_shown.push(...event.notShown);
  });
  cleanups.push(() => {
    sync.destroy();
    grid.destroy();
  });

  return {
    grid,
    store,
    sync,
    sent,
    not_shown,
    confirm,
    otherTabSaves: () => {
      version += stored.length;
      sent.push(...stored.map(({ clientMutationId: client_mutation_id }) => client_mutation_id));
    },
    stored_ids: () => stored.map(({ clientMutationId: client_mutation_id }) => client_mutation_id),
    asked_rows: () => asked_rows,
    notices: () => host.querySelector(".sheetwrite-notices")?.textContent ?? "",
    answer: async () => {
      for (let round = 0; round < 6; round += 1) {
        await settle();
        const now = answers;
        answers = [];
        for (const answer of now) answer();
      }
      await settle();
    },
  };
}

function after(operations: readonly DocumentOp[]) {
  const store = new SheetwriteStore(workbook(SMALL));
  store.loadPage("s", 0, [{ start: 0, end: KEYS.length, keys: KEYS }], rows_from(0, SMALL));
  for (const operation of operations) {
    expect(store.applyTransaction({ patches: [operation] }).status).toBe("applied");
  }
  const cells = shown_cells(store);
  store.dispose();
  return cells;
}

/** What a server sends that has saved `operations`. */
function rows_after(operations: readonly DocumentOp[]): DataSourcePage["rows"] {
  return after(operations).map((cells) => {
    const inputs = cells.map(({ value, is_bold }) => ({
      value: { kind: "literal" as const, value },
      ...(is_bold ? { style: { bold: true } } : {}),
    }));
    return { a: inputs[0]!, b: inputs[1]! };
  }) as DataSourcePage["rows"];
}

const typed: DocumentOp = {
  op: "set",
  addr: { sheet: "s", row: 1, col: 1 },
  value: { kind: "literal", value: "typed" },
};
const bold: DocumentOp = { op: "setRangeStyle", range: range(3, 0, 4, 1), style: { bold: true } };
const cut: DocumentOp[] = [
  { op: "moveCells", range: range(2, 0, 2, 1), to: { sheet: "s", row: 8, col: 0 } },
];
const edits: Array<[name: string, operations: DocumentOp[]]> = [
  ["a typed value", [typed]],
  ["a format", [bold]],
  ["a clear", [{ op: "clearRange", range: range(2, 0, 3, 1) }]],
  ["a cut", cut],
  [
    "a sort between two edits",
    [
      bold,
      {
        op: "permuteRows",
        range: range(3, 0, 5, 1),
        encoding: ROW_ORDER_ENCODING,
        order: encodeRowOrder(Uint32Array.from([2, 0, 1])),
      },
      typed,
    ],
  ],
];

describe("edits from before a reload", () => {
  describe.each(["paged", "dense"] as const)("in a %s sheet", (mode) => {
    it.each(edits)(
      "show %s once its rows are there, and are sent in order",
      async (_name, operations) => {
        const { store, sync, sent, not_shown, confirm, answer } = reopen(operations, {
          mode,
          rowsOnceSent: rows_after(operations),
        });
        confirm();
        // An app may load rows only after this.
        await sync.ready();
        const ids = operations.map((_operation, index) => `m${index + 1}`);
        expect(not_shown).toEqual(ids);

        await answer();
        expect(shown_cells(store)).toEqual(after(operations));
        expect(await sync.flush()).toMatchObject({ status: "saved" });
        await answer();
        expect(sent).toEqual(ids);
        expect(shown_cells(store)).toEqual(after(operations));
      },
    );
  });

  it("ask for one more reload when the server takes an edit that the grid can't apply", async () => {
    // No such row in this grid.
    const outside: DocumentOp = { op: "removeRows", sheet: "s", at: 500, count: 1 };
    const first = reopen([outside, typed]);
    const asked: string[] = [];
    first.sync.on(({ type }) => asked.push(type));
    await first.sync.ready();
    await first.answer();
    expect(first.not_shown).toEqual(["m1", "m2"]);
    await expect(first.sync.flush()).rejects.toThrow("m1 were not applied");
    expect(asked).toContain("reload-required");
    expect(first.stored_ids()).toEqual(["m1", "m2"]);

    // Offline first: the rows of this test's server never contain a saved edit.
    const second = reopen([outside, typed], { serverVersion: 2, initialConnection: "offline" });
    await second.sync.ready();
    await second.answer();
    second.sync.setOnline(true);
    expect(await second.sync.flush()).toMatchObject({ status: "saved" });
    expect(second.sent).toEqual(["m1", "m2"]);
    expect(second.stored_ids()).toEqual([]);
    expect(shown_cells(second.store)).toEqual(after([typed]));
  });

  it("don't wait when they change nothing any more", async () => {
    const plain: DocumentOp = { ...bold, style: { bold: false } };
    const clear: DocumentOp = { op: "clearRange", range: range(2, 0, 3, 1) };
    const { sync, sent, answer } = reopen([clear, clear, plain, typed]);
    await sync.ready();
    await answer();
    expect(await sync.flush()).toMatchObject({ status: "saved" });
    expect(sent).toEqual(["m1", "m2", "m3", "m4"]);
  });

  it("don't stop at one for a sheet that is gone", async () => {
    const gone = { sheet: "gone", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } };
    const { store, sync, not_shown, answer } = reopen([{ ...bold, range: gone }, typed], {
      initialConnection: "offline",
    });
    await sync.ready();
    await answer();
    expect(not_shown).toEqual(["m1", "m2"]);
    expect(sync.pendingCount).toBe(2);
    expect(shown_cells(store)).toEqual(after([typed]));
  });

  const new_row: DocumentOp = { op: "addRows", sheet: "s", at: 0, count: 1 };

  it("open the sheet for all edits after a second when they are only values", async () => {
    jest.useFakeTimers();
    try {
      const far: DocumentOp = { ...typed, addr: { sheet: "s", row: NEVER_BROUGHT, col: 1 } };
      const { grid, sync, notices, answer } = reopen([far], {
        rowCount: 1_000,
        initialConnection: "offline",
      });
      await sync.ready();
      await answer();
      expect(grid.applyTransaction({ patches: [new_row] }).status).toBe("rejected");

      jest.advanceTimersByTime(1_000);
      expect(grid.applyTransaction({ patches: [new_row] }).status).toBe("applied");
      expect(notices()).toBe("");
    } finally {
      jest.useRealTimers();
    }
  });

  it("let the user type offline, and never cover what was typed", async () => {
    jest.useFakeTimers();
    try {
      // Both were sent before the reload; the server has only the first.
      const clear: DocumentOp = { op: "clearRange", range: range(0, 0, 3, 1) };
      const { grid, store, sync, sent, notices, answer } = reopen([bold, clear], {
        serverVersion: 2,
        initialConnection: "offline",
      });
      await sync.ready();
      await answer();
      expect(grid.applyTransaction({ patches: [typed] }).status).toBe("applied");
      expect(grid.applyTransaction({ patches: cut })).toMatchObject({
        status: "rejected",
        issues: [{ message: expect.stringContaining("You can still type") }],
      });
      jest.advanceTimersByTime(60_000);
      expect(notices()).toContain("still waiting to be saved");

      sync.setOnline(true);
      expect(await sync.flush()).toMatchObject({ status: "saved" });
      expect(sent).toHaveLength(3);
      expect(shown_cells(store)).toEqual(after([clear, typed]));
      expect(grid.applyTransaction({ patches: cut }).status).toBe("applied");
    } finally {
      jest.useRealTimers();
    }
  });

  const link: DocumentOp = {
    op: "setHyperlink",
    sheet: "s",
    hyperlink: {
      id: "link",
      target: { kind: "external", url: "https://example.com/" },
      ranges: [range(4, 0, 4, 0)],
    },
  };
  const merge = { r0: 6, c0: 0, r1: 6, c1: 1 };
  const old_width: DocumentOp = { op: "setColumn", sheet: "s", col: 0, patch: { width: 50 } };
  /** Its rows don't come, so it holds back all edits after it until the server has confirmed it. */
  const never_shown: DocumentOp = {
    ...bold,
    range: range(NEVER_BROUGHT, 0, NEVER_BROUGHT, 1),
  };
  const old_note: DocumentOp = { op: "setNote", addr: { sheet: "s", row: 0, col: 0 }, text: "old" };

  it.each<[name: string, late: DocumentOp, newer: DocumentOp]>([
    ["a value", typed, { ...typed, value: { kind: "literal", value: "newer" } }],
    ["a column width", old_width, { ...old_width, patch: { width: 200 } }],
    ["a note", old_note, { ...old_note, text: "newer" }],
    ["a removed note", { ...old_note, text: null }, { ...old_note, text: null }],
  ])("never cover %s that is newer, and leave nothing unsaved", async (_name, late, newer) => {
    const { grid, store, sync, answer } = reopen([never_shown, late], {
      rowCount: 1_000,
      initialConnection: "offline",
    });
    grid.applyRemoteOperations([old_note]);
    await sync.ready();
    await answer();
    expect(grid.applyTransaction({ patches: [newer] }).status).toBe("applied");
    sync.setOnline(true);
    expect(await sync.flush()).toMatchObject({ status: "saved" });

    const server = new SheetwriteStore(workbook(SMALL));
    server.loadPage("s", 0, [{ start: 0, end: KEYS.length, keys: KEYS }], rows_from(0, SMALL));
    for (const operation of [old_note, late, newer]) {
      server.applyTransaction({ patches: [operation] });
    }
    const around = ({
      columns,
      notes,
    }: ReturnType<typeof store.getWorkbook>["sheets"][number]) => ({
      widths: columns.map(({ width }) => width),
      notes: notes ?? [],
    });
    expect(shown_cells(store)).toEqual(shown_cells(server));
    expect(around(store.getWorkbook().sheets[0]!)).toEqual(around(server.getWorkbook().sheets[0]!));
    expect(store.getPagedStats("s").dirtyCells).toBe(0);
    server.dispose();
  });

  it.each<[name: string, late: DocumentOp, newer: DocumentOp]>([
    ["merge", { op: "addMerge", sheet: "s", merge }, { op: "removeMerge", sheet: "s", merge }],
    ["link", link, { op: "removeHyperlink", sheet: "s", id: "link" }],
  ])(
    "refuse a newer change of a %s only until the earlier one is there",
    async (_name, late, newer) => {
      const { grid, sync } = reopen([never_shown, late], {
        rowCount: 1_000,
        initialConnection: "offline",
      });
      await sync.ready();
      expect(grid.applyTransaction({ patches: [newer] }).status).toBe("rejected");
      sync.setOnline(true);
      await sync.flush();
      expect(grid.applyTransaction({ patches: [newer] }).status).toBe("applied");
    },
  );

  it("refuse any edit of a sheet whose cells may have moved on the server", async () => {
    const sort = edits.find(([name]) => name.startsWith("a sort"))![1][1]!;
    const { grid, sync, answer } = reopen([sort], {
      serverVersion: 2,
      initialConnection: "offline",
    });
    await sync.ready();
    await answer();
    expect(grid.applyTransaction({ patches: [typed] })).toMatchObject({
      status: "rejected",
      issues: [{ message: expect.stringContaining("could land in the wrong place") }],
    });
    sync.setOnline(true);
    await sync.flush();
    expect(grid.applyTransaction({ patches: [typed] }).status).toBe("applied");
  });

  it("stay closed when a listener of the grid closes the synchronization", async () => {
    const { grid, store, sync, answer } = reopen([typed, bold], { initialConnection: "offline" });
    grid.on("change", () => sync.destroy());
    await sync.ready();
    await answer();
    expect(sync.pendingCount).toBe(0);
    expect(shown_cells(store)).toEqual(after([typed]));
  });

  it("show no notice on a grid that is gone", async () => {
    jest.useFakeTimers();
    try {
      const { grid, sync, notices } = reopen([bold], { initialConnection: "offline" });
      await sync.ready();
      grid.destroy();
      expect(() => jest.advanceTimersByTime(1_000)).not.toThrow();
      expect(notices()).toBe("");
      expect(document.body.textContent).not.toContain("last visit");
    } finally {
      jest.useRealTimers();
    }
  });

  it("of 0.8.1 are shown and sent like today's", async () => {
    const link = { id: "link", target: { kind: "external", url: "https://example.com/" } };
    const old = {
      op: "setHyperlink",
      sheet: "s",
      hyperlink: { ...link, range: range(4, 0, 5, 1) },
    } as unknown as DocumentOp;
    const { store, sync, sent, answer } = reopen([old, typed]);
    await sync.ready();
    await answer();
    expect(store.exportSnapshot().sheets[0]!.hyperlinks).toEqual([
      expect.objectContaining({ ...link, ranges: [range(4, 0, 5, 1)] }),
    ]);
    expect(shown_cells(store)).toEqual(after([typed]));

    expect(await sync.flush()).toMatchObject({ status: "saved" });
    expect(sent).toEqual(["m1", "m2"]);
  });

  it("aren't applied twice when the server has them, and the user hears that they wait", async () => {
    jest.useFakeTimers();
    try {
      // The rows of this server don't show the cut, so a second one would be visible.
      const { store, sync, not_shown, notices, answer } = reopen(cut, {
        serverVersion: 2,
        initialConnection: "offline",
      });
      await sync.ready();
      await answer();
      jest.advanceTimersByTime(1_000);
      expect(not_shown).toEqual([]);
      expect(notices()).toContain("still waiting to be saved");

      sync.setOnline(true);
      expect(await sync.flush()).toMatchObject({ status: "saved" });
      expect(shown_cells(store)).toEqual(after([]));
      expect(notices()).not.toContain("still waiting to be saved");
    } finally {
      jest.useRealTimers();
    }
  });

  it("don't load a large sheet: a format of a million rows appears when it is saved", async () => {
    const rows = 1_000_000;
    const format: DocumentOp = { ...bold, range: range(0, 0, rows - 1, 1) };
    const { store, sync, asked_rows, answer } = reopen([format], { rowCount: rows });
    await sync.ready();
    await answer();
    expect(asked_rows()).toBeLessThan(5_000);
    expect(store.getCell({ sheet: "s", row: 0, col: 0 }).style?.bold).not.toBe(true);

    expect(await sync.flush()).toMatchObject({ status: "saved" });
    expect(store.getCell({ sheet: "s", row: 0, col: 0 }).style?.bold).toBe(true);
  });

  it("keep their order when an earlier one has to wait for its save", async () => {
    const rows = 1_000_000;
    const all_bold: DocumentOp = { ...bold, range: range(0, 0, rows - 1, 1) };
    const first_plain: DocumentOp = {
      ...bold,
      range: range(0, 0, 0, 1),
      style: { bold: false },
    };
    const { store, sync, answer } = reopen([all_bold, first_plain], {
      rowCount: rows,
      initialConnection: "offline",
    });
    await sync.ready();
    await answer();
    sync.setOnline(true);
    await sync.flush();
    const is_bold = (row: number) => store.getCell({ sheet: "s", row, col: 0 }).style?.bold;
    expect(is_bold(0)).not.toBe(true);
    expect(is_bold(1)).toBe(true);
  });

  it("aren't made twice when their rows arrive while they are sent", async () => {
    const { store, sync, sent, confirm, answer } = reopen(cut, {
      initialConnection: "offline",
      rowsOnceSent: rows_after(cut),
    });
    await sync.ready();
    sync.setOnline(true);
    await settle();
    expect(sent).toEqual(["m1"]);
    await answer();
    expect(shown_cells(store)).toEqual(after(cut));

    confirm();
    expect(await sync.flush()).toMatchObject({ status: "saved" });
    await answer();
    expect(shown_cells(store)).toEqual(after(cut));
  });

  it("are read again when another tab has saved them first", async () => {
    const {
      store,
      sync,
      answer,
      otherTabSaves: other_tab_saves,
    } = reopen(cut, {
      initialConnection: "offline",
      rowsOnceSent: rows_after(cut),
    });
    await sync.ready();
    other_tab_saves();
    await answer();
    sync.setOnline(true);
    expect(await sync.flush()).toMatchObject({ status: "saved" });
    await answer();
    expect(shown_cells(store)).toEqual(after(cut));
  });

  it("fit the rows when another tab saved removed rows while requests were on their way", async () => {
    const remove: DocumentOp = { op: "removeRows", sheet: "s", at: 3, count: 2 };
    const {
      store,
      sync,
      answer,
      otherTabSaves: other_tab_saves,
    } = reopen([remove], {
      initialConnection: "offline",
      rowsOnceSent: rows_from(0, SMALL).toSpliced(3, 2),
    });
    await sync.ready();
    // The requests count with a server that doesn't have the change; their answers do.
    await settle();
    other_tab_saves();
    await sync.applyVersionedOperation({
      version: 2,
      operations: [remove],
      clientMutationId: "m1",
    });
    expect(sync.pendingCount).toBe(0);
    await answer();
    const first_column = shown_cells(store).map(([cell]) => cell!.value);
    expect(first_column.slice(0, SMALL - 2)).toEqual([0, 1, 2, 5, 6, 7, 8, 9, 10, 11]);
  });

  it("tell the user while they wait, and refuse edits on top of them until then", async () => {
    jest.useFakeTimers();
    try {
      const { grid, sync, notices, answer } = reopen([bold]);
      await sync.ready();
      await settle();
      expect(grid.applyTransaction({ patches: [new_row] })).toMatchObject({
        status: "rejected",
        issues: [{ message: expect.stringContaining("Changes from your last visit") }],
      });
      expect(notices()).toBe("");
      jest.advanceTimersByTime(1_000);
      expect(notices()).toContain("still waiting to be saved");

      await answer();
      expect(notices()).not.toContain("still waiting to be saved");
      expect(grid.applyTransaction({ patches: [new_row] }).status).toBe("applied");
    } finally {
      jest.useRealTimers();
    }
  });
});
