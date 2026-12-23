// The user can go on editing while a file is written, and the file has one state of the workbook.

import { beforeAll, describe, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
  toXlsxWorkbookStream,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { installCanvasTestStubs } from "@sheetwrite/core/testing";

import { xlsxAddon } from "../src/index.js";
import { book, cellsOf, formula, sheet } from "./workbook-fixtures.js";

/** Enough that an export pauses many times. */
const ROWS = 20_000;

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

function long_book(): WorkbookSnapshot {
  const rows = Array.from({ length: ROWS }, (_, row) => [
    row,
    `text ${row}`,
    formula(`=A${row + 1}*2`),
  ]);
  return book([sheet("first", "First", rows), sheet("second", "Second", rows)]);
}

/** Changes a value, a text, the rows and a sheet's name, each differently every time. */
function edit(store: SheetwriteStore, round: number): void {
  const at = (row: number, col: number) => ({ sheet: "second", row, col });
  const { status } = store.applyTransaction({
    patches: [
      { op: "set", addr: at(ROWS - 1, 0), value: { kind: "literal", value: -round } },
      { op: "set", addr: at(ROWS - 2, 1), value: { kind: "literal", value: `edited ${round}` } },
      { op: "addRows", sheet: "second", at: ROWS >> 1, count: 1 },
      { op: "renameSheet", sheet: "second", name: `Renamed ${round}` },
    ],
  });
  expect(status).toBe("applied");
}

/** Edits `store` in every turn of the event loop until `work` is done. */
async function while_editing<T>(store: SheetwriteStore, work: Promise<T>): Promise<[T, number]> {
  let is_done = false;
  const settled = work.finally(() => {
    is_done = true;
  });
  let round = 0;
  while (!is_done) {
    await new Promise((resolve) => setTimeout(resolve, 0));
    if (!is_done) edit(store, ++round);
  }
  return [await settled, round];
}

/** That the name, the row count and the last value of `file` all come from the same edit. */
async function expect_one_state(file: Uint8Array): Promise<void> {
  const read = await fromXlsxWorkbook(file);
  const second = read.sheets[1]!;
  // Each edit adds one row, above the value that it has just written.
  const edits = second.rowCount - ROWS;
  const cells = cellsOf(read, 1);

  expect(second.name).toBe(edits === 0 ? "Second" : `Renamed ${edits}`);
  expect(cells.length).toBe(ROWS * 3);
  const last = cells.find(({ row, col }) => row === (edits === 0 ? ROWS - 1 : ROWS) && col === 0);
  expect(last?.value).toEqual({ kind: "literal", value: edits === 0 ? ROWS - 1 : -edits });
  expect(cellsOf(read, 0)).toEqual(cellsOf(long_book(), 0));
}

/** Each way to export a store, or a snapshot of it. */
const EXPORTS: Record<string, (store: SheetwriteStore) => Promise<Uint8Array>> = {
  toXlsxWorkbook: (store) => toXlsxWorkbook(store),
  toXlsxWorkbookStream: async (store) =>
    new Uint8Array(await new Response(toXlsxWorkbookStream(store)).arrayBuffer()),
  "toXlsxWorkbook of a snapshot": (store) => toXlsxWorkbook(store.exportSnapshot()),
};

describe("an export while the user edits", () => {
  it("has one state of the workbook", async () => {
    using store = SheetwriteStore.fromSnapshot(long_book());
    const [file, rounds] = await while_editing(store, toXlsxWorkbook(store));
    expect(rounds).toBeGreaterThan(0);
    await expect_one_state(file);
  }, 30_000);

  it.each(Object.keys(EXPORTS))(
    "doesn't mind edits of another workbook: %s",
    async (name) => {
      using store = SheetwriteStore.fromSnapshot(long_book());
      using other = SheetwriteStore.fromSnapshot(long_book());
      const write = EXPORTS[name]!;
      const before = await write(store);

      const [file, rounds] = await while_editing(other, write(store));
      expect(rounds).toBeGreaterThan(0);
      expect(Buffer.compare(file, before)).toBe(0);
    },
    30_000,
  );

  const CHANGES: Record<string, (store: SheetwriteStore, round: number) => void> = {
    "values, rows and a name": edit,
    "a deleted sheet": (store, round) => {
      if (round > 1) return;
      const { status } = store.applyTransaction({
        patches: [{ op: "removeSheet", sheet: "second" }],
      });
      expect(status).toBe("applied");
    },
  };

  it.each(Object.keys(CHANGES))(
    "streams the workbook as it was at its start: %s",
    async (name) => {
      using store = SheetwriteStore.fromSnapshot(long_book());
      const before = await toXlsxWorkbook(store);
      const chunks: Uint8Array[] = [];
      for await (const chunk of toXlsxWorkbookStream(store)) {
        chunks.push(chunk);
        CHANGES[name]!(store, chunks.length);
      }

      expect(chunks.length).toBeGreaterThan(2);
      expect(Buffer.compare(Buffer.concat(chunks), before)).toBe(0);
    },
    30_000,
  );

  it.each(["dense", "paged"] as const)(
    "doesn't take rows that arrive from the host after its start: %s",
    async (storage) => {
      const page_rows = ROWS / 2;
      const columns = [{ start: 0, end: 2, keys: ["number", "text"] }];
      using store = new SheetwriteStore(
        {
          activeSheet: "host",
          sheets: [
            {
              id: "host",
              name: "Host",
              rowCount: ROWS,
              columns: [
                { key: "number", header: "Number", width: 80, type: "general" },
                { key: "text", header: "Text", width: 80, type: "general" },
              ],
            },
          ],
        },
        undefined,
        { storage },
      );
      const load_page = (first_row: number, version: string) => {
        const rows = Array.from({ length: page_rows }, (_, index) => ({
          number: first_row + index,
          text: `${version} ${first_row + index}`,
        }));
        store.loadPage("host", first_row, columns, rows);
      };
      load_page(0, "early");
      load_page(page_rows, "early");
      const before = await toXlsxWorkbook(store);

      const chunks: Uint8Array[] = [];
      for await (const chunk of toXlsxWorkbookStream(store)) {
        chunks.push(chunk);
        load_page(page_rows, `late ${chunks.length}`);
      }

      expect(chunks.length).toBeGreaterThan(2);
      expect(Buffer.compare(Buffer.concat(chunks), before)).toBe(0);
      expect(store.getCell({ sheet: "host", row: ROWS - 1, col: 1 }).resolved).toBe(
        `late ${chunks.length} ${ROWS - 1}`,
      );
    },
    30_000,
  );

  it("streams the workbook as it was at its start: undo and redo", async () => {
    const restore = installCanvasTestStubs();
    const host = document.createElement("div");
    document.body.append(host);
    const grid = createGridFromSnapshot(host, long_book());
    try {
      const before = await toXlsxWorkbook(grid);
      const at = { sheet: "second", row: ROWS - 1, col: 0 };
      const chunks: Uint8Array[] = [];
      for await (const chunk of toXlsxWorkbookStream(grid)) {
        chunks.push(chunk);
        const value = { kind: "literal", value: -chunks.length } as const;
        expect(grid.applyTransaction({ patches: [{ op: "set", addr: at, value }] }).status).toBe(
          "applied",
        );
        grid.undo();
        grid.redo();
        grid.undo();
        expect(grid.store.getCell(at).resolved).toBe(ROWS - 1);
      }

      expect(chunks.length).toBeGreaterThan(2);
      expect(Buffer.compare(Buffer.concat(chunks), before)).toBe(0);
    } finally {
      grid.destroy();
      host.remove();
      restore();
    }
  }, 30_000);

  it("writes two states of a workbook at once", async () => {
    using store = SheetwriteStore.fromSnapshot(long_book());
    const first = await toXlsxWorkbook(store);
    const early = toXlsxWorkbookStream(store).getReader();
    const chunks = [(await early.read()).value!];
    edit(store, 1);
    const second = await toXlsxWorkbook(store);
    for (let next = await early.read(); !next.done; next = await early.read()) {
      chunks.push(next.value);
      edit(store, chunks.length);
    }

    expect(Buffer.compare(Buffer.concat(chunks), first)).toBe(0);
    await expect_one_state(second);
    expect((await fromXlsxWorkbook(second)).sheets[1]!.name).toBe("Renamed 1");
  }, 30_000);

  it("leaves the store as usable as before when the reader stops", async () => {
    using store = SheetwriteStore.fromSnapshot(long_book());
    const reader = toXlsxWorkbookStream(store).getReader();
    await reader.read();
    edit(store, 1);
    await reader.cancel();
    edit(store, 2);

    await expect_one_state(await toXlsxWorkbook(store));
  }, 30_000);
});
