import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  createGrid,
  type DataSource,
  type DataSourcePage,
  type DocumentOp,
  type Grid,
  initSheetwrite,
  SheetwriteStore,
} from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { transactionStorageRevision } from "../src/transaction-admission.js";
import type { ChangeEvent, MutationIssue, Range, Workbook } from "../src/types.js";

const ROWS = 32;
const LOADED_ROWS = 16;
const KEYS = ["a", "b"];

type ServerRow = Record<string, number>;

const cleanups: Array<() => void> = [];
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

function workbook(): Workbook {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80, type: "general" as const }));
  return { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }] };
}

function server_rows(): ServerRow[] {
  return Array.from({ length: ROWS }, (_, row) => ({ a: row + 1, b: (row + 1) * 10 }));
}

const pending = new Map<number, FrameRequestCallback>();

function flush_frames(): void {
  while (pending.size > 0) {
    const callbacks = [...pending.values()];
    pending.clear();
    for (const callback of callbacks) callback(performance.now());
  }
}

function type_at(grid: Grid, host: HTMLElement, row: number, col: number, text: string): void {
  grid.setSelection({ kind: "cell", addr: { sheet: "s", row, col } });
  grid.beginEdit(row, col, text);
  const editor = host.querySelector<HTMLTextAreaElement>(".sheetwrite-editor");
  if (!editor) throw new Error("the editor did not open");
  editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
}

function partly_loaded_grid(mode: "paged" | "dense") {
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 600 }, clientHeight: { value: 900 } });
  document.body.appendChild(host);
  const rows = server_rows();
  const requested: number[] = [];
  const answers: Array<() => Promise<DataSourcePage>> = [];
  const datasource: DataSource = {
    capabilities: { columns: "windowed" },
    getRows: ({ start, end, columns }) => {
      requested.push(start);
      const { promise, resolve } = Promise.withResolvers<DataSourcePage>();
      answers.push(() => {
        resolve({ start, columns, rows: rows.slice(start, end) });
        return promise;
      });
      return promise;
    },
  };
  const grid = createGrid(host, {
    workbook: workbook(),
    datasource,
    datasourceStorage: { mode, chunkRows: 16 },
  });
  const { store } = grid;
  if (!(store instanceof SheetwriteStore)) throw new Error("the grid made another store");
  const load = (start: number, end: number) =>
    store.loadPage("s", start, [{ start: 0, end: 2, keys: KEYS }], rows.slice(start, end));
  load(0, LOADED_ROWS);

  const sent: DocumentOp[] = [];
  store.on("change", (event: ChangeEvent) => sent.push(...event.transaction.patches));
  const issues: MutationIssue[] = [];
  grid.on("mutation-rejected", (event) => issues.push(...event.issues));
  /** Answers with the rows as they were before any edit. */
  const answer_requests = async () => {
    // The grid waits for these promises too, and since before this line does.
    await Promise.all(answers.splice(0).map((answer) => answer()));
    flush_frames();
  };

  cleanups.push(() => grid.destroy());
  return {
    grid,
    store,
    host,
    sent,
    issues,
    requested,
    answers,
    answer_requests,
    load_rest: () => load(LOADED_ROWS, ROWS),
  };
}

function shown_cells(store: SheetwriteStore) {
  return Array.from({ length: ROWS }, (_, row) =>
    KEYS.map((_key, col) => {
      const { resolved, style } = store.getCell({ sheet: "s", row, col });
      return { resolved, is_bold: style?.bold === true };
    }),
  );
}

function with_server<T>(sent: readonly DocumentOp[], read: (server: SheetwriteStore) => T): T {
  const server = new SheetwriteStore(workbook());
  server.loadPage("s", 0, [{ start: 0, end: 2, keys: KEYS }], server_rows());
  for (const patch of sent) {
    expect(server.applyTransaction({ patches: [patch] }).status).toBe("applied");
  }

  const result = read(server);
  server.dispose();
  return result;
}

function server_after(sent: readonly DocumentOp[]): unknown[][] {
  return with_server(sent, (server) =>
    shown_cells(server).map((cells) => cells.map(({ resolved }) => resolved)),
  );
}

const SERVER_CELLS = server_rows().map((row) => KEYS.map((key) => row[key]));

function range(r0: number, c0: number, r1: number, c1: number): Range {
  return { sheet: "s", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

const block = range(20, 0, 21, 1);
const five = { kind: "literal", value: 5 } as const;
const edits: Array<[name: string, patches: DocumentOp[], unread: Range[]]> = [
  [
    "set",
    [{ op: "set", addr: { sheet: "s", row: 20, col: 0 }, value: five }],
    [range(20, 0, 20, 0)],
  ],
  [
    "two sets, one over a loaded cell",
    [
      { op: "set", addr: { sheet: "s", row: 1, col: 0 }, value: five },
      { op: "set", addr: { sheet: "s", row: 20, col: 1 }, value: five },
    ],
    [range(20, 1, 20, 1)],
  ],
  [
    "a sparse setRange",
    [{ op: "setRange", range: block, cells: [{ rowOffset: 1, colOffset: 1, value: five }] }],
    [range(21, 1, 21, 1)],
  ],
  [
    "a full setRange",
    [
      {
        op: "setRange",
        range: range(15, 0, 16, 0),
        cells: [
          { rowOffset: 0, colOffset: 0, value: five },
          { rowOffset: 1, colOffset: 0, value: five },
        ],
      },
    ],
    [range(16, 0, 16, 0)],
  ],
  [
    "setBlock",
    [{ op: "setBlock", range: block, block: { rowCount: 2, colCount: 2, values: [1, 2, 3, 4] } }],
    [block],
  ],
  ["clearRange", [{ op: "clearRange", range: block }], [block]],
  ["setRangeStyle", [{ op: "setRangeStyle", range: block, style: { bold: true } }], [block]],
  ["addMerge", [{ op: "addMerge", sheet: "s", merge: { r0: 20, c0: 0, r1: 21, c1: 1 } }], [block]],
  [
    "moveCells onto cells that are not loaded",
    [{ op: "moveCells", range: range(0, 0, 0, 1), to: { sheet: "s", row: 20, col: 0 } }],
    [range(20, 0, 20, 1)],
  ],
  [
    "permuteRows",
    [
      {
        op: "permuteRows",
        range: block,
        encoding: ROW_ORDER_ENCODING,
        order: encodeRowOrder(Uint32Array.of(1, 0)),
      },
    ],
    [block],
  ],
];

function writes_values({ op }: DocumentOp): boolean {
  return op === "set" || op === "setRange" || op === "setBlock";
}

describe.each(["paged", "dense"] as const)(
  "an edit in a %s sheet with rows still loading",
  (mode) => {
    it.each(edits)(
      "%s is refused by name, then applies and undoes once they are here",
      (_name, patches, unread) => {
        const { grid, store, sent, issues, load_rest } = partly_loaded_grid(mode);

        const refused = grid.applyTransaction({ patches });
        expect(refused).toMatchObject({
          status: "rejected",
          issues: [{ kind: "incomplete-data", ranges: unread }],
        });
        expect(issues).toHaveLength(1);
        grid.undo();
        expect(sent).toEqual([]);
        expect(store.getCellLoadState({ sheet: "s", row: 20, col: 0 })).toBe("unloaded");

        load_rest();
        expect(grid.applyTransaction({ patches }).status).toBe("applied");
        grid.undo();
        expect(server_after(sent)).toEqual(SERVER_CELLS);
      },
    );

    it.each(edits.filter(([, [patch]]) => patch !== undefined && writes_values(patch)))(
      "%s from another client stays when a page asked for earlier arrives",
      async (_name, patches) => {
        const { grid, store, answers, answer_requests } = partly_loaded_grid(mode);
        flush_frames();
        expect(answers.length).toBeGreaterThan(0);

        expect(grid.applyRemoteOperations(patches).status).toBe("applied");
        while (answers.length > 0) await answer_requests();

        expect(store.getCellLoadState({ sheet: "s", row: 22, col: 0 })).not.toBe("unloaded");
        expect(shown_cells(store)).toEqual(with_server(patches, shown_cells));
      },
    );

    it("takes values into rows and sheets made here before their page comes", () => {
      const { grid, store } = partly_loaded_grid(mode);
      grid.insertRows(5);
      const inserted = { sheet: "s", row: 5, col: 0 };
      const set = (addr: typeof inserted) =>
        grid.applyTransaction({ patches: [{ op: "set", addr, value: five }] }).status;
      expect(set(inserted)).toBe("applied");
      grid.undo();
      expect(store.getCell(inserted).resolved).toBeNull();

      const { sheet } = grid.addSheet({ name: "New" });
      expect(set({ sheet, row: 2, col: 0 })).toBe("applied");
    });

    it("deletes the sheet and, as in Excel, keeps nothing to undo", () => {
      const { grid, sent } = partly_loaded_grid(mode);
      grid.addSheet({ id: "other", name: "Other" });
      expect(grid.removeSheet("s").status).toBe("applied");
      grid.undo();
      expect(sent.map((patch) => patch.op)).toEqual(["addSheet", "removeSheet"]);
    });

    it("a refused transaction leaves the cells it wrote unloaded", () => {
      const { store } = partly_loaded_grid(mode);
      const target = { sheet: "s", row: 20, col: 0 };
      const reader = { sheet: "s", row: 0, col: 1 };
      store.applyTransaction({
        patches: [{ op: "set", addr: reader, value: { kind: "formula", src: "=SUM(A1,A21)" } }],
      });
      const total = store.getCell(reader).resolved;
      const outcome = store.applyTransaction({
        patches: [
          { op: "set", addr: target, value: five },
          { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: five },
          { op: "addMerge", sheet: "s", merge: { r0: 2, c0: 0, r1: 3, c1: 1 } },
          { op: "moveCells", range: range(2, 0, 2, 0), to: { sheet: "s", row: 6, col: 0 } },
        ],
      });
      expect(outcome.status).toBe("rejected");
      expect(store.getCellLoadState(target)).toBe("unloaded");
      expect(store.getCell({ sheet: "s", row: 0, col: 0 }).resolved).toBe(1);
      expect(store.getCell(reader).resolved).toBe(total);
    });

    it("says beside the cell why typing into it changed nothing, until its value is here", () => {
      const { grid, host, sent, load_rest } = partly_loaded_grid(mode);
      const card = () => host.querySelector(".sheetwrite-input-message")?.textContent ?? null;
      type_at(grid, host, 20, 0, "7");
      flush_frames();
      expect(sent).toEqual([]);
      expect(card()).toBe(
        "A21 is still loading and can't be changed yet. Try again when the values show.",
      );

      load_rest();
      type_at(grid, host, 20, 0, "7");
      flush_frames();
      expect(card()).toBeNull();
      expect(grid.store.getCell({ sheet: "s", row: 20, col: 0 }).resolved).toBe(7);
    });

    it.each<DocumentOp>([
      {
        op: "permuteRows",
        range: range(0, 0, ROWS - 1, 1),
        encoding: ROW_ORDER_ENCODING,
        order: encodeRowOrder(Uint32Array.from({ length: ROWS }, (_, row) => ROWS - 1 - row)),
      },
      { op: "moveRows", sheet: "s", from: 2, count: 3, to: 20 },
      { op: "moveColumns", sheet: "s", from: 0, count: 1, to: 1 },
      { op: "moveCells", range: range(14, 0, 17, 0), to: { sheet: "s", row: 4, col: 1 } },
    ])("shows no blank for an unread cell that another client moved: $op", (patch) => {
      const { grid, store, requested } = partly_loaded_grid(mode);
      flush_frames();
      requested.length = 0;
      expect(grid.applyRemoteOperations([patch]).status).toBe("applied");
      flush_frames();

      const after = server_after([patch]);
      const shown: unknown[][] = after.map((cells, row) =>
        cells.map((_cell, col) => {
          const addr = { sheet: "s", row, col };
          return store.getCellLoadState(addr) === "unloaded"
            ? "unread"
            : store.getCell(addr).resolved;
        }),
      );
      const unread = shown.flat().filter((cell) => cell === "unread");
      expect(unread.length).toBeGreaterThanOrEqual(ROWS * KEYS.length - LOADED_ROWS * 2 - 4);
      expect(shown).toEqual(
        after.map((cells, row) =>
          cells.map((cell, col) => (shown[row]?.[col] === "unread" ? "unread" : cell)),
        ),
      );
      expect(requested).not.toEqual([]);
    });

    it("copies nothing from cells still loading and says so", async () => {
      const { grid, host } = partly_loaded_grid(mode);
      grid.setSelection({ kind: "range", range: range(15, 0, 17, 1) });
      expect(await grid.actions.copy()).toBe("rejected");
      expect(host.querySelector(".sheetwrite-notices")?.textContent).toContain(
        "A17:B18 is still loading",
      );
    });
  },
);

it("counts the cells of a sort across inserted rows as saved once the server confirms it", () => {
  const { grid, store } = partly_loaded_grid("paged");
  let revision: bigint | undefined;
  store.on("change", (event: ChangeEvent) => {
    revision = transactionStorageRevision(event.transaction);
  });
  const sort: DocumentOp = {
    op: "permuteRows",
    range: range(0, 0, 5, 1),
    encoding: ROW_ORDER_ENCODING,
    order: encodeRowOrder(Uint32Array.of(5, 4, 3, 2, 1, 0)),
  };

  const inserted = grid.applyTransaction({
    patches: [{ op: "addRows", sheet: "s", at: 2, count: 2 }],
  });
  expect(inserted.status).toBe("applied");
  expect(grid.applyTransaction({ patches: [sort] }).status).toBe("applied");
  expect(store.getPagedStats("s").dirtyCells).toBe(12);

  store.acknowledgeOperations([sort], revision);
  expect(store.getPagedStats("s").dirtyCells).toBe(0);
});
