import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { validateTransactionResources } from "../src/document-protocol.js";
import { SheetwriteError } from "../src/errors.js";
import { buildGrid } from "../src/grid-start.js";
import {
  AUTO_FIT_CHUNK_CELLS,
  DEFAULT_THEME,
  GridImpl,
  initSheetwrite,
  measureMaxElementHeight,
} from "../src/grid.js";
import { releaseEngineMemory } from "../src/index.js";
import { fittedWidths } from "../src/panels/pivot-fit-widths.js";
import { pivotFitHostOf } from "../src/pivot-fit.js";
import { PLAIN_LOOK } from "../src/plain-look.js";
import { IncompleteDataError, SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { registerGridTransactionAdmission } from "../src/transaction-admission.js";
import type {
  ApplyTransactionResult,
  CellAddress,
  CellScalar,
  ChangeEvent,
  DataSourcePage,
  DataSourceRequest,
  DocumentOp,
  GridOptions,
  Store,
  Workbook,
  WorkbookSnapshot,
} from "../src/types.js";
import { setXlsxTableExportBackend } from "../src/xlsx-slots.js";
import {
  coveredPage,
  keepXlsxSlots,
  makeColumnarData,
  makeWorkbook,
  mountHost,
  scrollerOf,
} from "./fixtures.js";

const NO_LOOPS: readonly (readonly CellAddress[])[] = [];

/** A pure-JS Store double; `getCell` is a tripwire for hot-path misuse. */
function make_fake_store(
  workbook: Workbook,
  hooks: { onGetCell?: () => void; onWindow?: () => void } = {},
): Store {
  return {
    getWorkbook: () => workbook,
    getCell: () => {
      hooks.onGetCell?.();
      throw new Error("Store.getCell must not be called in the render hot path");
    },
    getFormula: () => null,
    getSpillAnchor: () => null,
    circularReferences: () => NO_LOOPS,
    recalculateVolatile: () => {},
    getVisibleWindow: (sheet, rows, cols) => {
      hooks.onWindow?.();
      const n = Math.max(0, (rows.end - rows.start) * cols.length);
      const values: CellScalar[] = new Array(n);
      for (let i = 0; i < n; i++) values[i] = `v${i}`;
      return {
        sheet,
        stringPoolEpoch: 0,
        rows,
        cols,
        values,
        styleIds: new Uint32Array(n),
        styles: [PLAIN_LOOK],
      };
    },
    ensureColumns: () => {},
    applyTransaction: () => ({ status: "noop", epoch: 0, reason: "empty" }),
    on: () => () => {},
    viewRowCount: (sheet) => workbook.sheets.find((s) => s.id === sheet)?.rowCount ?? 0,
  };
}

let restore_stubs: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

let restore_xlsx_slots = keepXlsxSlots();

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
  restore_xlsx_slots = keepXlsxSlots();
});

afterEach(() => {
  restore_stubs();
  restore_xlsx_slots();
});

const WINDOWED_DATASOURCE = { columns: "windowed" } as const;

function expect_editor(host: HTMLElement): HTMLTextAreaElement {
  const node = host.querySelector("textarea.sheetwrite-editor");
  expect(node).toBeInstanceOf(HTMLTextAreaElement);
  if (!(node instanceof HTMLTextAreaElement)) {
    throw new Error("expected grid editor textarea");
  }

  return node;
}

/** Serves `text` from navigator.clipboard while `run` runs, then puts the clipboard back. */
async function with_clipboard_text(text: string, run: () => Promise<void>): Promise<void> {
  const descriptor = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { readText: async () => text },
  });
  try {
    await run();
  } finally {
    if (descriptor) Object.defineProperty(navigator, "clipboard", descriptor);
    else Reflect.deleteProperty(navigator, "clipboard");
  }
}

function type_into_focused_cell(host: HTMLElement, value: string, key = "F2"): void {
  host.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));

  const editor = expect_editor(host);
  editor.value = value;
  editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
}

describe("Grid editing (Layer 3)", () => {
  it("stores nothing but the cell's own number when Enter leaves its text alone", () => {
    const workbook = makeWorkbook(2);
    const column = workbook.sheets[0]?.columns[1];
    if (!column) throw new Error("expected the amount column in the fixture");
    column.numberLocale = "de-DE";
    const host = mountHost();
    const grid = buildGrid(host, { workbook, data: makeColumnarData(2) });
    const addr = { sheet: "s1", row: 0, col: 1 };
    const write = (value: number) =>
      grid.store.applyTransaction({
        patches: [{ op: "set", addr, value: { kind: "literal", value } }],
      });
    /** Opens the cell on `before` and presses Enter; `meanwhile` is someone else's edit. */
    const edit = (before: number, meanwhile?: number, typed?: string) => {
      write(before);
      grid.setSelection({ kind: "cell", addr });
      host.dispatchEvent(new KeyboardEvent("keydown", { key: "F2", bubbles: true }));
      const editor = expect_editor(host);
      const shown = editor.value;
      if (meanwhile !== undefined) write(meanwhile);
      if (typed !== undefined) editor.value = typed;
      editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      return [shown, grid.store.getCell(addr).resolved];
    };

    expect(edit(1 / 3)).toEqual(["0,333333333333333", 1 / 3]);
    expect(edit(1.5)).toEqual(["1,5", 1.5]);
    // Someone else's number stays, also one that shows the same 15 digits.
    expect(edit(1.5, 7)).toEqual(["1,5", 7]);
    expect(edit(1 / 3, 0.3333333333333331)).toEqual(["0,333333333333333", 0.3333333333333331]);
    // What the person typed is stored, and not the other number's further digits.
    expect(edit(1.5, 1 / 3, "0,333333333333333")).toEqual(["1,5", 0.333333333333333]);
    grid.destroy();
  });

  // The merge covers rows 3 to 5 of the first two columns.
  it.each([
    { hidden: "a row above", row: 1, last: 5 },
    { hidden: "the first row", row: 3, last: 5 },
    { hidden: "a middle row", row: 4, last: 5 },
    { hidden: "the last row", row: 5, last: 4 },
  ])("a merged cell stays one cell when $hidden is hidden", ({ row, last }) => {
    const workbook = makeWorkbook(8);
    workbook.sheets[0]!.merges = [{ r0: 3, c0: 0, r1: 5, c1: 1 }];
    const host = mountHost();
    const grid = buildGrid(host, { workbook, data: makeColumnarData(8) });
    grid.hideRows([row]);
    const type_at = (at: number, value: string) => {
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: grid.viewRowOf(at)!, col: 1 } });
      type_into_focused_cell(host, value);
    };
    type_at(last, "merged");
    type_at(6, "77");
    expect(grid.store.getCell({ sheet: "s1", row: 3, col: 0 }).resolved).toBe("merged");
    expect(grid.store.getCell({ sheet: "s1", row: 6, col: 1 }).resolved).toBe(77);
    grid.destroy();
  });

  it("pastes across hidden columns without changing them and undoes in one step", async () => {
    const workbook = makeWorkbook(2);
    const sheet = workbook.sheets[0];
    const hidden_column = sheet?.columns[1];
    if (!hidden_column) throw new Error("expected the amount column in the fixture");
    hidden_column.visible = false;
    const grid = buildGrid(mountHost(), { workbook, data: makeColumnarData(2) });
    const changes: ChangeEvent[] = [];
    grid.on("change", (event) => changes.push(event));
    const read_cells = () =>
      [0, 1].map((row) =>
        [0, 1, 2].map((col) => grid.store.getCell({ sheet: "s1", row, col }).resolved),
      );
    await with_clipboard_text("Alice\tParis\nBob\tTokyo", async () => {
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
      expect(await grid.actions.paste()).toBe("done");
      expect(read_cells()).toEqual([
        ["Alice", 0.5, "Paris"],
        ["Bob", 10.5, "Tokyo"],
      ]);
      grid.undo();
      expect(read_cells()).toEqual([
        ["Customer 0", 0.5, "Phnom Penh"],
        ["Customer 1", 10.5, "Tokyo"],
      ]);
      expect(changes.map((event) => event.commitReason)).toEqual(["paste", "undo"]);
    });
    grid.destroy();
  });

  it("grows the sheet to hold a paste longer and wider than it, as Excel's sheet does (#952)", async () => {
    // 5 rows by 40 columns from B2, on a sheet of 3 rows by 3 columns.
    const text = Array.from({ length: 5 }, (_, row) =>
      Array.from({ length: 40 }, (_, col) => row * 100 + col).join("\t"),
    ).join("\n");
    const grid = buildGrid(mountHost(), { workbook: makeWorkbook(3), data: makeColumnarData(3) });
    const sheet = () => grid.store.getWorkbook().sheets[0]!;
    await with_clipboard_text(text, async () => {
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
      expect(await grid.actions.paste()).toBe("done");
      expect(sheet().rowCount).toBe(6);
      expect(sheet().columns.length).toBe(41);
      expect(grid.store.getCell({ sheet: "s1", row: 5, col: 40 }).resolved).toBe(439);

      // One undo takes back the cells and the added rows.
      grid.undo();
      expect(sheet().rowCount).toBe(3);
      expect(grid.store.getCell({ sheet: "s1", row: 1, col: 1 }).resolved).toBe(10.5);
    });
    grid.destroy();
  });

  it("requests the required datasource window fields and consumes its page", async () => {
    const workbook = makeWorkbook(20);
    let captured: DataSourceRequest | undefined;
    const grid = new GridImpl(mountHost(), {
      workbook,
      datasource: {
        capabilities: WINDOWED_DATASOURCE,
        getRows: async (request: DataSourceRequest) => {
          captured ??= request;
          return coveredPage(request, [{ name: "Structured", amount: 7, city: "Paris" }]);
        },
      },
    });

    await Promise.resolve();
    await Promise.resolve();
    if (!captured) throw new Error("datasource request was not issued");
    expect(captured).toMatchObject({
      sheet: "s1",
      start: 0,
      revision: 0,
    });
    expect(captured.end).toBeGreaterThan(captured.start);
    expect(captured.columns).toEqual([{ start: 0, end: 3, keys: ["name", "amount", "city"] }]);
    expect(captured.signal).toBeInstanceOf(AbortSignal);
    expect(grid.store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("Structured");
    grid.destroy();
  });

  it("preserves a newer local literal edit when a stale page resolves", async () => {
    const workbook = makeWorkbook(20);
    const { promise, resolve } = Promise.withResolvers<DataSourcePage>();
    let request: DataSourceRequest | undefined;
    const grid = new GridImpl(mountHost(), {
      workbook,
      datasource: {
        capabilities: WINDOWED_DATASOURCE,
        getRows: (next) => {
          request ??= next;
          return promise;
        },
      },
    });
    const addr = { sheet: "s1", row: 0, col: 0 };
    grid.store.applyTransaction({
      patches: [{ op: "set", addr, value: { kind: "literal", value: "local" } }],
    });
    if (!request) throw new Error("datasource request was not issued");
    resolve(coveredPage(request, [{ name: "stale server" }]));
    await promise;
    await Promise.resolve();

    expect(grid.store.getCell(addr).resolved).toBe("local");
    grid.destroy();
  });

  it("double-clicking a column border fits the whole column, as autoFitColumns does", () => {
    const rows = 300;
    const build = () => {
      const workbook = makeWorkbook(rows);
      const store = new SheetwriteStore(workbook);
      store.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: "s1", row: rows - 1, col: 0 },
            value: { kind: "literal", value: "a long value far below the visible rows" },
          },
        ],
      });
      return { workbook, store };
    };

    const reference = build();
    const fitted = new GridImpl(mountHost(), { workbook: reference.workbook }, reference.store);
    fitted.autoFitColumns([0]);
    const expected_width = reference.workbook.sheets[0]!.columns[0]!.width;
    fitted.destroy();

    const { workbook, store } = build();
    const host = mountHost();
    const grid = new GridImpl(host, { workbook }, store);
    try {
      const border = DEFAULT_THEME.rowHeaderWidth + workbook.sheets[0]!.columns[0]!.width - 1;
      scrollerOf(host).dispatchEvent(
        new MouseEvent("dblclick", {
          clientX: border,
          clientY: DEFAULT_THEME.headerHeight / 2,
          bubbles: true,
        }),
      );
      expect(workbook.sheets[0]!.columns[0]!.width).toBe(expected_width);
    } finally {
      grid.destroy();
    }
  });

  it("undo restores a formula source instead of only its resolved value", () => {
    const workbook = makeWorkbook(10);
    const store = new SheetwriteStore(workbook, makeColumnarData(10));
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 1 },
          value: { kind: "literal", value: 10 },
        },
        {
          op: "set",
          addr: { sheet: "s1", row: 1, col: 1 },
          value: { kind: "literal", value: 5 },
        },
        {
          op: "set",
          addr: { sheet: "s1", row: 2, col: 1 },
          value: { kind: "formula", src: "=B1+B2*2" },
        },
      ],
    });
    const host = mountHost();
    const grid = new GridImpl(host, { workbook }, store);
    const addr = { sheet: "s1", row: 2, col: 1 };

    grid.setSelection({ kind: "cell", addr });
    type_into_focused_cell(host, "7");
    expect(store.getFormula(addr)).toBeNull();
    expect(store.getCell(addr).resolved).toBe(7);

    grid.undo();

    expect(store.getFormula(addr)).toBe("=B1+B2*2");
    expect(store.getCell(addr).resolved).toBe(20);

    grid.destroy();
  });

  it("applies arbitrary patches as one undoable Grid transaction", () => {
    const workbook = makeWorkbook(10);
    const store = new SheetwriteStore(workbook, makeColumnarData(10));
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const first = { sheet: "s1", row: 0, col: 0 };
    const second = { sheet: "s1", row: 1, col: 1 };
    const events: number[] = [];
    grid.on("change", (event) => events.push(event.transaction.patches.length));

    grid.applyTransaction({
      patches: [
        { op: "set", addr: first, value: { kind: "literal", value: "Batch" } },
        { op: "set", addr: second, value: { kind: "literal", value: 99 } },
      ],
    });

    expect(events).toEqual([2]);
    expect(store.getCell(first).resolved).toBe("Batch");
    expect(store.getCell(second).resolved).toBe(99);

    grid.undo();
    expect(store.getCell(first).resolved).toBe("Customer 0");
    expect(store.getCell(second).resolved).toBe(10.5);

    grid.redo();
    expect(store.getCell(first).resolved).toBe("Batch");
    expect(store.getCell(second).resolved).toBe(99);

    grid.destroy();
  });
});

describe("Grid transaction resource ingress", () => {
  const rows_after_top = [null, 0.5, 10.5, 20.5, 30.5, 40.5, 50.5];
  it.each<{ remote: DocumentOp; localReplay?: boolean; col?: number; expected: CellScalar[] }>([
    { remote: { op: "addRows", sheet: "s1", at: 0, count: 1 }, expected: rows_after_top },
    {
      remote: { op: "addRows", sheet: "s1", at: 0, count: 1 },
      localReplay: true,
      expected: rows_after_top,
    },
    {
      remote: { op: "removeRows", sheet: "s1", at: 0, count: 1 },
      expected: [10.5, 20.5, 30.5, 40.5, 50.5],
    },
    {
      remote: { op: "removeRows", sheet: "s1", at: 3, count: 1 },
      expected: [0.5, 10.5, 20.5, 40.5, 50.5],
    },
    {
      remote: {
        op: "addColumns",
        sheet: "s1",
        at: 0,
        columns: [{ key: "peer", header: "Peer", width: 80 }],
      },
      col: 2,
      expected: [0.5, 10.5, 20.5, 30.5, 40.5, 50.5],
    },
  ])(
    "undoes a local edit that a remote $remote.op moved",
    ({ remote, localReplay: local_replay, col = 1, expected }) => {
      const grid = new GridImpl(mountHost(), {
        workbook: makeWorkbook(6),
        data: makeColumnarData(6),
      });
      const edit = {
        op: "set",
        addr: { sheet: "s1", row: 3, col: 1 },
        value: { kind: "literal", value: 999 },
      } as const;
      expect(grid.applyTransaction({ patches: [edit] }).status).toBe("applied");
      expect(grid.applyRemoteOperations([remote], { localReplay: local_replay }).status).toBe(
        "applied",
      );
      grid.undo();
      const values = expected.map(
        (_, row) => grid.store.getCell({ sheet: "s1", row, col }).resolved,
      );
      expect(values).toEqual(expected);
      grid.destroy();
    },
  );

  it.each([
    { remoteBetween: false, valueAfterUndo: 0.5 },
    { remoteBetween: true, valueAfterUndo: 999 },
  ])(
    "fits columns into the undo step of the edit before them, unless a remote operation came between (remote: $remoteBetween)",
    ({ remoteBetween: remote_between, valueAfterUndo: value_after_undo }) => {
      const grid = new GridImpl(mountHost(), {
        workbook: makeWorkbook(6),
        data: makeColumnarData(6),
      });
      const host = pivotFitHostOf(grid);
      if (host === undefined) throw new Error("no pivot fit host");
      const width = () => grid.store.getWorkbook().sheets[0]!.columns[1]!.width;
      const before = width();
      const edit = {
        op: "set",
        addr: { sheet: "s1", row: 0, col: 1 },
        value: { kind: "literal", value: 999 },
      } as const;
      expect(grid.applyTransaction({ patches: [edit] }).status).toBe("applied");
      const join = host.joinToken();
      if (remote_between) {
        const remote = {
          op: "set",
          addr: { sheet: "s1", row: 5, col: 2 },
          value: { kind: "literal", value: 7 },
        } as const;
        expect(grid.applyRemoteOperations([remote]).status).toBe("applied");
      }
      host.fitColumns(
        { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 5, col: 1 } },
        join,
        fittedWidths,
      );
      expect(width()).not.toBe(before);

      grid.undo();
      expect(width()).toBe(before);
      expect(grid.store.getCell({ sheet: "s1", row: 0, col: 1 }).resolved).toBe(value_after_undo);
      grid.destroy();
    },
  );

  it.each([
    { laterEdit: false, first: 0.5, second: 10.5 },
    { laterEdit: true, first: 7, second: 5 },
  ])(
    "reverts an edit and the commits joined to it, leaving nothing to redo, unless a later edit came (later: $laterEdit)",
    ({ laterEdit: later_edit, first, second }) => {
      const grid = new GridImpl(mountHost(), {
        workbook: makeWorkbook(6),
        data: makeColumnarData(6),
      });
      const host = pivotFitHostOf(grid);
      if (host === undefined) throw new Error("no pivot fit host");
      const cells = () =>
        [0, 1].map((row) => grid.store.getCell({ sheet: "s1", row, col: 1 }).resolved);
      const set = (row: number, literal: number) =>
        ({
          op: "set",
          addr: { sheet: "s1", row, col: 1 },
          value: { kind: "literal", value: literal },
        }) as const;
      expect(grid.applyTransaction({ patches: [set(0, 999)] }).status).toBe("applied");
      const join = host.joinToken();
      if (join === null) throw new Error("no join token");
      expect(host.commitJoined([set(1, 5)], join).status).toBe("applied");
      if (later_edit) grid.applyTransaction({ patches: [set(0, 7)] });

      host.revertLast(join);
      expect(cells()).toEqual([first, second]);
      grid.redo();
      expect(cells()).toEqual([first, second]);
      grid.destroy();
    },
  );

  it("reports an undo whose restore payload exceeds the limit and still undoes older edits", () => {
    const rows = 200;
    // The forward clear is one small range operation; its undo restores every
    // cleared value, which is well above this limit.
    const grid = new GridImpl(mountHost(), {
      workbook: makeWorkbook(rows),
      data: makeColumnarData(rows),
      transactionResourceLimits: { maxEncodedBytes: 256 },
    });
    const rejections: Array<{ kind: string; resource?: string }> = [];
    grid.on("mutation-rejected", ({ issues }) => {
      for (const issue of issues) {
        rejections.push({
          kind: issue.kind,
          resource: "resource" in issue ? issue.resource : undefined,
        });
      }
    });
    const edited = { sheet: "s1", row: 0, col: 1 };
    const cleared = { sheet: "s1", row: 5, col: 0 };

    expect(
      grid.applyTransaction({
        patches: [{ op: "set", addr: edited, value: { kind: "literal", value: 7 } }],
      }).status,
    ).toBe("applied");
    expect(
      grid.applyTransaction({
        patches: [
          {
            op: "clearRange",
            range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: rows - 1, col: 2 } },
            contents: true,
            style: false,
          },
        ],
      }).status,
    ).toBe("applied");

    grid.undo();
    expect(rejections).toEqual([{ kind: "resource-limit", resource: "encoded-bytes" }]);
    expect(grid.store.getCell(cleared).resolved).toBeNull();

    grid.undo();
    expect(grid.store.getCell(edited).resolved).toBe(0.5);
    expect(grid.store.getCell(cleared).resolved).toBeNull();
    expect(rejections).toHaveLength(1);
    grid.destroy();
  });

  it("undo restores every cell of a text clear across engine releases on both history stacks", async () => {
    const rows = 1_000;
    const cols = 300;
    const columns = Array.from({ length: cols }, (_, col) => ({
      key: `text${col}`,
      header: `Text ${col}`,
      width: 100,
    }));
    const grid = new GridImpl(mountHost(), {
      workbook: {
        activeSheet: "s1",
        sheets: [{ id: "s1", name: "Text", rowCount: rows + 1, columns }],
      },
      data: {
        rowCount: rows,
        columns: Object.fromEntries(
          columns.map((column, col) => [
            column.key,
            Array.from(
              { length: rows },
              (_, row) =>
                `Customer record ${String(row * cols + col).padStart(6, "0")} — saved value`,
            ),
          ]),
        ),
      },
    });
    try {
      const older = { sheet: "s1", row: rows, col: 0 };
      const newer = { sheet: "s1", row: rows, col: 1 };
      expect(
        grid.applyTransaction({
          patches: [{ op: "set", addr: older, value: { kind: "literal", value: "older edit" } }],
        }).status,
      ).toBe("applied");
      expect(
        grid.applyTransaction({
          patches: [
            {
              op: "clearRange",
              range: {
                sheet: "s1",
                start: { row: 0, col: 0 },
                end: { row: rows - 1, col: cols - 1 },
              },
              contents: true,
              style: false,
            },
          ],
        }).status,
      ).toBe("applied");
      expect(grid.store.getCell({ sheet: "s1", row: 999, col: 299 }).resolved).toBeNull();
      expect(
        grid.applyTransaction({
          patches: [{ op: "set", addr: newer, value: { kind: "literal", value: "newer edit" } }],
        }).status,
      ).toBe("applied");
      grid.undo();
      expect(grid.store.getCell(newer).resolved).toBeNull();
      if (!(grid.store instanceof SheetwriteStore))
        throw new Error("Expected an engine-owned store");
      const materializations = grid.store.getRangeMutationAllocationStats().historyMaterializations;
      await releaseEngineMemory();
      expect(grid.store.getRangeMutationAllocationStats().historyMaterializations).toBe(
        materializations,
      );
      grid.undo();
      const restored = grid.store.getVisibleWindow(
        "s1",
        { start: 0, end: rows },
        columns.map((_, col) => col),
      ).values;
      let mismatches = 0;
      for (let offset = 0; offset < rows * cols; offset += 1) {
        if (
          restored[offset] !== `Customer record ${String(offset).padStart(6, "0")} — saved value`
        ) {
          mismatches += 1;
        }
      }
      expect(mismatches).toBe(0);
      await releaseEngineMemory();
      grid.undo();
      expect(grid.store.getCell(older).resolved).toBeNull();
      grid.redo();
      expect(grid.store.getCell(older).resolved).toBe("older edit");
      grid.redo();
      expect(grid.store.getCell({ sheet: "s1", row: 999, col: 299 }).resolved).toBeNull();
      await releaseEngineMemory();
      grid.redo();
      expect(grid.store.getCell(newer).resolved).toBe("newer edit");
    } finally {
      grid.destroy();
    }
  }, 30_000);
});

describe("setBlock arrays at every entry point", () => {
  const range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 1 } };
  const set_block = (values: CellScalar[], style_ids?: number[]): DocumentOp => ({
    op: "setBlock",
    range,
    block: {
      rowCount: 1,
      colCount: 2,
      values,
      ...(style_ids ? { styleTable: [{}, { font: { bold: true } }], styleIds: style_ids } : {}),
    },
  });
  const cell_at = (grid: GridImpl, col: number) =>
    grid.store.getCell({ sheet: "s1", row: 0, col }).resolved;
  /** An array whose entry `index` is a getter that counts its reads. */
  const with_getter = <T>(entries: T[], index: number, read: (count: number) => T) => {
    const counter = { reads: 0 };
    Object.defineProperty(entries, index, {
      enumerable: true,
      get() {
        counter.reads++;
        return read(counter.reads);
      },
    });
    return { entries, counter };
  };
  /** Text over the byte limit of `limited_grid`. */
  const over_limit = "kept, now longer than the byte limit allows";
  /** A grid whose byte limit fits `set_block(["kept", "text"])` exactly. */
  const limited_grid = (workbook = makeWorkbook(4)) => {
    const exact = validateTransactionResources([set_block(["kept", "text"])]);
    if (!exact.ok) throw new Error("expected a measurable block");
    return new GridImpl(mountHost(), {
      workbook,
      transactionResourceLimits: { maxEncodedBytes: exact.encodedBytes },
    });
  };
  /** Entry 0 becomes a getter that reads 1 the first time and `over_limit` after. */
  const small_then_over_limit = (operation: DocumentOp | undefined) => {
    if (operation?.op !== "setBlock") throw new Error("expected a setBlock");
    return with_getter<CellScalar>(operation.block.values, 0, (count) =>
      count === 1 ? 1 : over_limit,
    ).counter;
  };
  const entry_points: Array<
    [string, (grid: GridImpl, patches: DocumentOp[]) => ApplyTransactionResult]
  > = [
    ["grid.applyTransaction", (grid, patches) => grid.applyTransaction({ patches })],
    ["grid.applyRemoteOperations", (grid, patches) => grid.applyRemoteOperations(patches)],
    ["store.applyTransaction", (grid, patches) => grid.store.applyTransaction({ patches })],
  ];

  for (const [name, apply] of entry_points) {
    it(`${name} reads each values and styleIds entry once and uses that value everywhere`, () => {
      const grid = new GridImpl(mountHost(), { workbook: makeWorkbook(4) });
      const emitted: DocumentOp[] = [];
      grid.on("change", (event) => emitted.push(...event.transaction.patches));
      // Each read returns a new number, so any second read would store a different value.
      const values = with_getter<CellScalar>(["kept", 0], 1, (count) => count * 10);
      const style_ids = with_getter([0, 0], 1, (count) => count);

      expect(apply(grid, [set_block(values.entries, style_ids.entries)]).status).toBe("applied");
      expect(values.counter.reads).toBe(1);
      expect(style_ids.counter.reads).toBe(1);
      expect(cell_at(grid, 1)).toBe(10);
      expect(grid.store.getCell({ sheet: "s1", row: 0, col: 1 }).style).toMatchObject({
        font: { bold: true },
      });
      const operation = emitted[0];
      if (operation?.op !== "setBlock") throw new Error("expected the copied setBlock");
      expect(operation.block.values).toEqual(["kept", 10]);
      expect(operation.block.values).not.toBe(values.entries);
      expect(operation.block.styleIds).toEqual([0, 1]);
      if (name === "grid.applyTransaction") {
        // History keeps the measured value too.
        grid.undo();
        expect(cell_at(grid, 1)).toBeNull();
        grid.redo();
        expect(cell_at(grid, 1)).toBe(10);
      }
      expect(values.counter.reads).toBe(1);
      grid.destroy();
    });

    it(`${name} throws invalid-argument for an entry whose getter throws, and changes nothing`, () => {
      const grid = new GridImpl(mountHost(), { workbook: makeWorkbook(4) });
      let changes = 0;
      grid.on("change", () => {
        changes++;
      });
      const cause = new Error("entry unavailable");
      const values = with_getter<CellScalar>(["kept", 0], 1, () => {
        throw cause;
      });

      let failure: unknown;
      try {
        apply(grid, [set_block(values.entries)]);
      } catch (error) {
        failure = error;
      }
      expect(failure).toBeInstanceOf(SheetwriteError);
      expect(failure).toMatchObject({ code: "invalid-argument", operation: "transaction", cause });
      expect(cell_at(grid, 0)).toBeNull();
      expect(changes).toBe(0);
      grid.destroy();
    });

    it(`${name} still rejects holes, non-finite numbers and getters outside values and styleIds`, () => {
      const grid = new GridImpl(mountHost(), { workbook: makeWorkbook(4) });
      const holey: CellScalar[] = ["kept"];
      holey.length = 2;
      let other_reads = 0;
      const counted = <T>(value: T) => ({
        enumerable: true,
        get() {
          other_reads++;
          return value;
        },
      });
      const block_accessor = Object.defineProperty(
        { rowCount: 1, colCount: 2 },
        "values",
        counted(["a", "b"]),
      );
      const formulas: Array<[number, string]> = [[0, "=1"]];
      Object.defineProperty(formulas, 0, counted([0, "=1"]));
      const start = Object.defineProperty({ col: 0 }, "row", counted(0));
      const set_range_cells = [
        { rowOffset: 0, colOffset: 0, value: { kind: "literal", value: 1 } },
      ];
      Object.defineProperty(set_range_cells, 0, counted(set_range_cells[0]));
      const invalid = [
        set_block(holey),
        set_block(["kept", Number.NaN]),
        set_block(["kept", Number.POSITIVE_INFINITY]),
        { op: "setBlock", range, block: block_accessor },
        { op: "setBlock", range, block: { rowCount: 1, colCount: 2, values: [1, 2], formulas } },
        {
          op: "setBlock",
          range: { ...range, start },
          block: { rowCount: 1, colCount: 2, values: [1, 2] },
        },
        { op: "setRange", range, cells: set_range_cells },
      ] as unknown as DocumentOp[];
      for (const operation of invalid) {
        expect(apply(grid, [operation]).status).toBe("rejected");
      }
      expect(other_reads).toBe(0);
      expect(cell_at(grid, 0)).toBeNull();
      grid.destroy();
    });

    it(`${name} applies a block at the byte limit, rejects it one byte below, and stores the measured values when an operation from a change event is sent again`, () => {
      const exact = validateTransactionResources([set_block(["kept", "text"])]);
      if (!exact.ok) throw new Error("expected a measurable block");
      const below_limit = new GridImpl(mountHost(), {
        workbook: makeWorkbook(4),
        transactionResourceLimits: { maxEncodedBytes: exact.encodedBytes - 1 },
      });
      let rejections = 0;
      below_limit.on("mutation-rejected", () => {
        rejections += 1;
      });
      expect(apply(below_limit, [set_block(["kept", "text"])])).toMatchObject({
        status: "rejected",
        issues: [{ kind: "resource-limit", resource: "encoded-bytes" }],
      });
      // A host or remote resource-limit rejection returns its issues and emits no event.
      expect(rejections).toBe(0);
      below_limit.destroy();

      const grid = limited_grid();
      const emitted: DocumentOp[] = [];
      grid.on("change", (event) => emitted.push(...event.transaction.patches));
      expect(apply(grid, [set_block(["kept", "text"])]).status).toBe("applied");
      const kept = emitted[0];
      if (!kept) throw new Error("expected the emitted setBlock");
      const getter = small_then_over_limit(kept);

      expect(apply(grid, [kept]).status).toBe("applied");
      expect(getter.reads).toBe(1);
      expect(cell_at(grid, 0)).toBe(1);
      grid.destroy();
    });

    it(`${name} rejects a hole that Array.prototype would fill`, () => {
      const grid = new GridImpl(mountHost(), { workbook: makeWorkbook(4) });
      const holey: CellScalar[] = ["kept"];
      holey.length = 2;
      Object.defineProperty(Array.prototype, 1, {
        value: "inherited",
        configurable: true,
        writable: true,
      });
      const result = (() => {
        try {
          return apply(grid, [set_block(holey)]);
        } finally {
          delete (Array.prototype as unknown as Record<number, unknown>)[1];
        }
      })();
      expect(result.status).toBe("rejected");
      expect(cell_at(grid, 1)).toBeNull();
      grid.destroy();
    });
  }

  it.each([
    [
      "a permission callback",
      true,
      (grid: GridImpl) => {
        let installed = false;
        grid.setProtectionResolver(({ operation }) => {
          if (!installed) small_then_over_limit(operation);
          installed = true;
          return "allow";
        });
      },
    ],
    [
      "a sync guard",
      false,
      (grid: GridImpl) => {
        registerGridTransactionAdmission(grid, {
          reserve: (operations) => {
            small_then_over_limit(operations[0]);
            return { ok: true, reservation: { cancel: () => {}, finish: () => {} } };
          },
        });
      },
    ],
  ] as const)("re-measures an entry %s turned into a getter", (_source, protect, install) => {
    // The resolver is asked only about edits to a protected range.
    const workbook = makeWorkbook(4);
    if (protect) workbook.sheets[0]!.protectedRanges = [{ id: "locked", ranges: [range] }];
    const grid = limited_grid(workbook);
    install(grid);
    expect(grid.applyTransaction({ patches: [set_block(["kept", "text"])] }).status).toBe(
      "rejected",
    );
    expect(cell_at(grid, 0)).toBeNull();
    grid.destroy();
  });
});

describe("Grid theme contract: setTheme merges, replaceTheme replaces", () => {
  it("setTheme merges into the current theme and replaceTheme replaces it", () => {
    const workbook = makeWorkbook(10);
    const grid = new GridImpl(mountHost(), { workbook }, make_fake_store(workbook));

    grid.setTheme({ bg: "#ff0000" });
    grid.setTheme({ fg: "#123456" });
    expect(grid.getEffectiveTheme()).toMatchObject({ bg: "#ff0000", fg: "#123456" });

    grid.replaceTheme({ fg: "#654321" });
    expect(grid.getEffectiveTheme()).toMatchObject({ bg: DEFAULT_THEME.bg, fg: "#654321" });

    grid.destroy();
  });

  it("reads a dark ancestor's `.sheetwrite` custom properties into the canvas theme", () => {
    const style = document.createElement("style");
    style.textContent =
      '[data-theme="dark"] .sheetwrite { --sheetwrite-bg: #0b0b0c; --sheetwrite-fg: #e7e7e7; }';
    document.head.append(style);
    const stage = document.createElement("div");
    stage.dataset.theme = "dark";
    document.body.append(stage);
    const host = mountHost();
    stage.append(host);
    const workbook = makeWorkbook(10);

    try {
      const grid = new GridImpl(host, { workbook }, make_fake_store(workbook));
      expect(grid.getTheme()).toMatchObject({ bg: "#0b0b0c", fg: "#e7e7e7" });
      grid.destroy();
    } finally {
      style.remove();
      stage.remove();
    }
  });

  it("a theme change repaints the built-in toolbar, find bar, and menus", async () => {
    const workbook = makeWorkbook(10);
    const host = mountHost();
    // A real store: the toolbar's value boxes read the active cell's style,
    // which the fake store's `getCell` tripwire refuses.
    const store = new SheetwriteStore(workbook);
    const grid = new GridImpl(host, { workbook, config: { toolbar: true } }, store);
    // The toolbar loads lazily; awaiting its module runs the grid's mount first.
    await import("../src/ribbon/command-toolbar.js");
    expect(host.querySelector(".sheetwrite-toolbar")).not.toBeNull();
    // The built-in widgets read their palette from custom properties seeded on
    // the grid root (host CSS can still override them per widget).
    const widget_color = (name: string) => host.style.getPropertyValue(name).trim();

    // A host switching to its dark palette.
    grid.replaceTheme({ headerBg: "#0b1220", headerFg: "#dce3ee", bg: "#121a28" });
    expect(widget_color("--sheetwrite-toolbar-bg")).toBe("#0b1220");
    expect(widget_color("--sheetwrite-toolbar-fg")).toBe("#dce3ee");
    expect(widget_color("--sheetwrite-widget-bg")).toBe("#121a28");

    grid.setTheme({ headerBg: "#f0f2f5" });
    expect(widget_color("--sheetwrite-toolbar-bg")).toBe("#f0f2f5");

    grid.destroy();
    store.dispose();
  });

  it("draws unstyled cells in the workbook default font, and in theme.font without one", () => {
    // The font each text was drawn in, read from the context at `fillText`.
    const drawn_fonts = new Map<string, string>();
    const stubbed_get_context = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (
      this: HTMLCanvasElement,
      ...args: unknown[]
    ) {
      const context: unknown = Reflect.apply(stubbed_get_context, this, args);
      if (typeof context !== "object" || context === null) return context;
      return new Proxy(context, {
        get(target, property) {
          if (property !== "fillText") return Reflect.get(target, property);
          return (text: string) => drawn_fonts.set(text, String(Reflect.get(target, "font")));
        },
      });
    } as typeof HTMLCanvasElement.prototype.getContext;
    const theme_font = '13px "Inter Variable", sans-serif';
    const paint = (workbook: Partial<WorkbookSnapshot["workbook"]>) => {
      drawn_fonts.clear();
      const store = SheetwriteStore.fromSnapshot({
        schemaVersion: 2,
        workbook: { activeSheet: "s1", ...workbook },
        sheets: [
          {
            id: "s1",
            name: "Sheet 1",
            order: 0,
            rowCount: 1,
            columns: [
              { key: "a", header: "A", width: 100 },
              { key: "b", header: "B", width: 100 },
            ],
            cells: [
              {
                startRow: 0,
                startCol: 0,
                rowCount: 1,
                colCount: 2,
                cells: [
                  { rowOffset: 0, colOffset: 0, value: { kind: "literal", value: "plain" } },
                  {
                    rowOffset: 0,
                    colOffset: 1,
                    value: { kind: "literal", value: "bold" },
                    style: { font: { bold: true } },
                  },
                ],
              },
            ],
          },
        ],
      });
      const grid = new GridImpl(
        mountHost(),
        { workbook: store.getWorkbook(), theme: { font: theme_font } },
        store,
      );
      grid.destroy();
      return [drawn_fonts.get("plain"), drawn_fonts.get("bold")];
    };

    expect(paint({})).toEqual([theme_font, `bold ${theme_font}`]);
    // 11pt Aptos Narrow, then fonts with close metrics for browsers without it, then the theme's.
    const workbook_font =
      '14.67px "Aptos Narrow", "Aptos", "Calibri", "Carlito", "Inter Variable", sans-serif';
    expect(
      paint({ defaultFont: { fontFamily: "Aptos Narrow", fontSize: (11 * 96) / 72 } }),
    ).toEqual([workbook_font, `bold ${workbook_font}`]);
  });
});

describe("Grid.setMinColumns", () => {
  it("fills the host width with empty columns only for a spreadsheet", () => {
    const column_count = (options: Partial<GridOptions>) => {
      const host = mountHost();
      const grid = new GridImpl(host, { ...options, workbook: makeWorkbook(5) });
      const count = host.querySelector('[role="grid"]')?.getAttribute("aria-colcount");
      grid.destroy();
      return count;
    };
    // The sheet's own three columns leave room for four more in the 800 px test host, and one past its edge.
    expect(column_count({})).toBe("8");
    // A data grid shows its own three columns, and pads only on request.
    expect(column_count({ presentation: "data-grid" })).toBe("3");
    expect(column_count({ presentation: "data-grid", minColumns: 6 })).toBe("6");

    // A sheet added later fills the width too.
    const later = mountHost();
    const added = new GridImpl(later, { workbook: makeWorkbook(5) });
    const one = { key: "a", header: "A", width: 100 };
    added.addSheet({ id: "later", name: "Later", rowCount: 5, columns: [one] });
    added.setActiveSheet("later");
    expect(later.querySelector('[role="grid"]')?.getAttribute("aria-colcount")).toBe("9");
    added.destroy();

    const host = mountHost();
    const grid = new GridImpl(host, { workbook: makeWorkbook(5), presentation: "data-grid" });
    grid.setMinColumns(5);
    expect(host.querySelector('[role="grid"]')?.getAttribute("aria-colcount")).toBe("5");
    grid.setMinColumns(undefined);
    expect(host.querySelector('[role="grid"]')?.getAttribute("aria-colcount")).toBe("3");
    grid.destroy();
  });

  it("adds empty columns only for the width that the sheet's own columns leave free", () => {
    const column_count = (widths: number[], theme: GridOptions["theme"] = {}) => {
      const host = mountHost();
      const columns = widths.map((width, index) => ({ key: `c${index}`, header: "", width }));
      const grid = new GridImpl(host, {
        workbook: { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: 5, columns }] },
        theme,
      });
      const count = host.querySelector('[role="grid"]')?.getAttribute("aria-colcount");
      grid.destroy();
      return count;
    };
    // The 800 px test host less the 48 px of row numbers: these fill it exactly, or more.
    expect(column_count([376, 376])).toBe("2");
    expect(column_count([800])).toBe("1");
    // Row numbers as wide as the theme makes them.
    expect(column_count([350, 350], { rowHeaderWidth: 100 })).toBe("2");
    // Many narrow columns leave room, which their number alone would hide.
    expect(column_count(Array.from({ length: 9 }, () => 20))).toBe("16");
  });

  it("opens on the active cell that a file saved in an empty column", () => {
    const host = mountHost();
    const columns = [{ key: "a", header: "", width: 800 }];
    const active_cell = { row: 1, col: 11 };
    const grid = new GridImpl(host, {
      workbook: {
        activeSheet: "s",
        sheets: [{ id: "s", name: "S", rowCount: 5, columns, activeCell: active_cell }],
      },
    });
    expect(grid.getActiveSheetCell()).toEqual({ sheet: "s", ...active_cell });
    grid.destroy();
  });

  it("fills the width again after a change of columns, zoom or window", () => {
    // The grid hears of its host's new width from a ResizeObserver; keep the one watching the host.
    const resized: Array<() => void> = [];
    const native_observer = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class implements ResizeObserver {
      constructor(private readonly callback: ResizeObserverCallback) {}
      observe(target: Element): void {
        if (target.parentElement === document.body) resized.push(() => this.callback([], this));
      }
      unobserve(): void {}
      disconnect(): void {}
    };
    const host = mountHost();
    const columns = ["a", "b"].map((key) => ({ key, header: "", width: 376 }));
    let grid: GridImpl;
    try {
      grid = new GridImpl(host, {
        workbook: { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: 5, columns }] },
      });
    } finally {
      globalThis.ResizeObserver = native_observer;
    }
    const shown = () => host.querySelector('[role="grid"]')?.getAttribute("aria-colcount");
    const patch = (change: { width?: number; visible?: boolean }) =>
      grid.applyTransaction({ patches: [{ op: "setColumn", sheet: "s", col: 0, patch: change }] });
    const widen = (width: number) => {
      Object.defineProperty(host, "clientWidth", { value: width, configurable: true });
      for (const hear of resized) hear();
    };
    expect(shown()).toBe("2");

    // 316 px are free: four columns of 100 px, and one past the edge.
    patch({ width: 60 });
    expect(shown()).toBe("7");
    patch({ width: 376 });
    expect(shown()).toBe("2");
    // The hidden column itself does not count as shown.
    patch({ visible: false });
    expect(shown()).toBe("6");
    patch({ visible: true });
    expect(shown()).toBe("2");

    widen(1_000);
    expect(shown()).toBe("5");
    widen(800);
    expect(shown()).toBe("2");
    grid.setZoom(0.5);
    expect(shown()).toBe("11");
    grid.setZoom(1);
    expect(shown()).toBe("2");

    // An empty column that the reader went to stays open.
    expect(grid.goToCell({ sheet: "s", row: 0, col: 9 })).toBe(true);
    expect(shown()).toBe("10");
    patch({ width: 300 });
    expect(shown()).toBe("10");
    grid.destroy();
  });

  it("guards table XLSX export by the backend-selected active sheet only", async () => {
    const workbook = makeWorkbook(5);
    workbook.sheets.push({
      id: "inactive",
      name: "Inactive",
      rowCount: 5,
      columns: workbook.sheets[0]!.columns.map((column) => ({ ...column })),
    });
    const store = new SheetwriteStore(workbook, undefined, {
      storage: "paged",
      chunkRows: 4,
      cacheBytes: 1024,
    });
    store.loadPage("s1", {
      start: 0,
      columns: [{ start: 0, end: 3, keys: ["name", "amount", "city"] }],
      rows: Array.from({ length: 5 }, (_, row) => ({
        name: `Customer ${row}`,
        amount: row * 10 + 0.5,
        city: "Tokyo",
      })),
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const reached_backend = new Error("active sheet passed completeness guard");
    setXlsxTableExportBackend({
      name: "sheet-scoped-completeness",
      toXlsxTable: async () => {
        throw reached_backend;
      },
    });

    try {
      expect(store.queryCapability("s1").status).toBe("complete");
      expect(store.queryCapability("inactive").status).toBe("incomplete");
      await expect(grid.exportXlsx("active.xlsx")).rejects.toMatchObject({
        code: "export-failed",
        operation: "xlsx-export",
        cause: reached_backend,
      });

      grid.setActiveSheet("inactive");
      await expect(grid.exportXlsx("incomplete.xlsx")).rejects.toThrow(IncompleteDataError);
    } finally {
      grid.destroy();
      store.dispose();
    }
  });
});

describe("Grid auto-fit", () => {
  it("matches small geometry while bounding and yielding large row and column reads", () => {
    const text = `${"wide ".repeat(40)}\nsecond wrapped line`;
    const small_workbook = makeWorkbook(1);
    const small_store = new SheetwriteStore(small_workbook);
    small_store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: text },
          style: { font: { size: 13.5 }, alignment: { wrapText: true } },
        },
      ],
    });
    const small_grid = new GridImpl(mountHost(), { workbook: small_workbook }, small_store);
    small_grid.autoFitRows({
      sheet: "s1",
      start: { row: 0, col: 0 },
      end: { row: 0, col: 0 },
    });
    small_grid.autoFitColumns([0]);
    const expected_height = small_workbook.sheets[0]!.rowHeights!.get(0)!;
    const expected_width = small_workbook.sheets[0]!.columns[0]!.width;

    const row_count = AUTO_FIT_CHUNK_CELLS + 1;
    const workbook = makeWorkbook(row_count);
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: row_count - 1, col: 0 },
          value: { kind: "literal", value: text },
          style: { font: { size: 13.5 }, alignment: { wrapText: true } },
        },
      ],
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const changes: ChangeEvent[] = [];
    grid.on("change", (event) => changes.push(event));
    const scheduled = new Map<number, FrameRequestCallback>();
    let next_frame = 1;
    const original_request_animation_frame = globalThis.requestAnimationFrame;
    const original_cancel_animation_frame = globalThis.cancelAnimationFrame;
    globalThis.requestAnimationFrame = ((callback: FrameRequestCallback): number => {
      const frame = next_frame++;
      scheduled.set(frame, callback);
      return frame;
    }) as typeof requestAnimationFrame;
    globalThis.cancelAnimationFrame = ((frame: number): void => {
      scheduled.delete(frame);
    }) as typeof cancelAnimationFrame;
    const drain = (): void => {
      let steps = 0;
      while (scheduled.size > 0) {
        if (++steps > 100) throw new Error("auto-fit scheduler did not quiesce");
        const [frame, callback] = scheduled.entries().next().value!;
        scheduled.delete(frame);
        callback(steps);
      }
    };
    const expect_bounded_reads = (): void => {
      const stats = grid.getAutoFitResourceStats();
      expect(stats.maxWindowCells).toBeLessThanOrEqual(AUTO_FIT_CHUNK_CELLS);
      expect(stats.windowRequests).toBeGreaterThanOrEqual(1);
      expect(stats.windowRequests).toBeLessThanOrEqual(Math.ceil(row_count / AUTO_FIT_CHUNK_CELLS));
      expect(stats.scheduledChunks).toBeGreaterThanOrEqual(1);
      expect(stats.scheduledChunks).toBeLessThanOrEqual(stats.windowRequests);
    };

    try {
      grid.resetAutoFitResourceStats();
      grid.autoFitRows({
        sheet: "s1",
        start: { row: 0, col: 0 },
        end: { row: row_count - 1, col: 0 },
      });
      expect(workbook.sheets[0]!.rowHeights).toBeUndefined();
      expect(scheduled.size).toBeGreaterThanOrEqual(1);
      drain();
      expect(workbook.sheets[0]!.rowHeights!.get(row_count - 1)).toBe(expected_height);
      expect(changes).toHaveLength(1);
      expect_bounded_reads();
      grid.undo();
      expect(workbook.sheets[0]!.rowHeights?.get(row_count - 1)).toBeUndefined();
      grid.redo();
      expect(workbook.sheets[0]!.rowHeights!.get(row_count - 1)).toBe(expected_height);

      changes.length = 0;
      grid.resetAutoFitResourceStats();
      grid.autoFitColumns([0]);
      expect(workbook.sheets[0]!.columns[0]!.width).toBe(160);
      expect(scheduled.size).toBeGreaterThanOrEqual(1);
      drain();
      expect(workbook.sheets[0]!.columns[0]!.width).toBe(expected_width);
      expect(changes).toHaveLength(1);
      expect_bounded_reads();
      grid.undo();
      expect(workbook.sheets[0]!.columns[0]!.width).toBe(160);
    } finally {
      globalThis.requestAnimationFrame = original_request_animation_frame;
      globalThis.cancelAnimationFrame = original_cancel_animation_frame;
      grid.destroy();
      store.dispose();
      small_grid.destroy();
      small_store.dispose();
    }
  });

  it("cancels chunked work on destroy without a late commit", () => {
    const row_count = AUTO_FIT_CHUNK_CELLS * 2;
    const workbook = makeWorkbook(row_count);
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: row_count - 1, col: 0 },
          value: { kind: "literal", value: "never measured ".repeat(20) },
        },
      ],
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const changes: ChangeEvent[] = [];
    grid.on("change", (event) => changes.push(event));
    const scheduled = new Map<number, FrameRequestCallback>();
    let next_frame = 1;
    const original_request_animation_frame = globalThis.requestAnimationFrame;
    const original_cancel_animation_frame = globalThis.cancelAnimationFrame;
    globalThis.requestAnimationFrame = ((callback: FrameRequestCallback): number => {
      const frame = next_frame++;
      scheduled.set(frame, callback);
      return frame;
    }) as typeof requestAnimationFrame;
    globalThis.cancelAnimationFrame = ((frame: number): void => {
      scheduled.delete(frame);
    }) as typeof cancelAnimationFrame;

    try {
      grid.autoFitColumns([0]);
      const [first_frame, first] = scheduled.entries().next().value!;
      scheduled.delete(first_frame);
      first(0);
      const late = scheduled.values().next().value;
      if (!late) throw new Error("expected auto-fit to yield before its second chunk");

      grid.destroy();
      late(1);

      expect(workbook.sheets[0]!.columns[0]!.width).toBe(160);
      expect(changes).toEqual([]);
    } finally {
      globalThis.requestAnimationFrame = original_request_animation_frame;
      globalThis.cancelAnimationFrame = original_cancel_animation_frame;
      grid.destroy();
      store.dispose();
    }
  });

  it("rejects incomplete paged ranges before measuring loading sentinels", () => {
    const workbook = makeWorkbook(20);
    const store = new SheetwriteStore(workbook, undefined, {
      storage: "paged",
      chunkRows: 4,
      cacheBytes: 1_000_000,
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    grid.resetAutoFitResourceStats();

    expect(() =>
      grid.autoFitRows({
        sheet: "s1",
        start: { row: 0, col: 0 },
        end: { row: 19, col: 2 },
      }),
    ).toThrow(IncompleteDataError);
    expect(() => grid.autoFitColumns([0])).toThrow(IncompleteDataError);
    expect(grid.getAutoFitResourceStats()).toMatchObject({
      windowRequests: 0,
      scheduledChunks: 0,
      committedPatches: 0,
    });

    grid.destroy();
    store.dispose();
  });

  it("fits the focused row of a sorted view, not the data row with the same number", () => {
    const workbook = makeWorkbook(5);
    // Amounts rise with the row, so a descending sort reverses the rows.
    const store = new SheetwriteStore(workbook, makeColumnarData(5));
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: `${"wide ".repeat(40)}\nsecond wrapped line` },
          style: { font: { size: 13.5 }, alignment: { wrapText: true } },
        },
      ],
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const sheet = workbook.sheets[0];
    if (!sheet) throw new Error("expected the fixture sheet");

    // A descending sort by amount shows data row 0 at view row 4.
    grid.setViewSort([{ col: 1, ascending: false }]);
    expect(grid.getCellInput(4, 0)?.address.row).toBe(0);
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 4, col: 0 } });
    grid.actions.autoFitRows();

    expect(sheet.rowHeights?.get(0)).toBeGreaterThan(DEFAULT_THEME.rowHeight);
    expect(sheet.rowHeights?.get(4)).toBeUndefined();

    grid.destroy();
    store.dispose();
  });
});

describe("Grid search over a custom store", () => {
  it("reports matches at data rows when the store sorts its visible window", () => {
    const workbook = makeWorkbook(5);
    const last_row = 4;
    const window = (
      sheet: string,
      rows: { start: number; end: number },
      cols: readonly number[],
      needle_row: number,
    ) => {
      const values = new Array<CellScalar>((rows.end - rows.start) * cols.length).fill(null);
      values[(needle_row - rows.start) * cols.length] = "needle";
      return {
        sheet,
        stringPoolEpoch: 0,
        rows,
        cols,
        values,
        styleIds: new Uint32Array(values.length),
        styles: [PLAIN_LOOK],
      };
    };
    // The store shows its rows in descending order: data row 4 is view row 0.
    const store: Store = {
      ...make_fake_store(workbook),
      getVisibleWindow: (sheet, rows, cols) => window(sheet, rows, cols, 0),
      getDataWindow: (sheet, rows, cols) => window(sheet, rows, cols, last_row),
    };
    const grid = new GridImpl(mountHost(), { workbook }, store);

    expect(grid.search("needle").matches).toEqual([{ sheet: "s1", row: last_row, col: 0 }]);

    grid.destroy();
  });
});

describe("transactional document metadata", () => {
  it("returns the view-sort outcome and restores data order", () => {
    const workbook = makeWorkbook(4);
    const store = new SheetwriteStore(workbook, makeColumnarData(4));
    const grid = new GridImpl(mountHost(), { workbook }, store);
    try {
      expect(grid.setViewSort([{ col: 1, ascending: false }])).toMatchObject({ status: "applied" });
      expect(grid.setViewSort([{ col: 1, ascending: true }])).toMatchObject({ status: "applied" });
      expect(store.dataRowAt("s1", 0)).toBe(0);
    } finally {
      grid.destroy();
    }
  });

  it("emits and histories merge, row height, freeze, conditional, and group operations", () => {
    const workbook = makeWorkbook(10);
    const store = new SheetwriteStore(workbook, makeColumnarData(10));
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const events: ChangeEvent[] = [];
    grid.on("change", (event) => events.push(event));

    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
    });
    grid.actions.merge();
    const merge_event = events.at(-1);
    if (!merge_event) throw new Error("expected merge to emit a transaction");
    const replay_workbook = makeWorkbook(10);
    const replay_store = new SheetwriteStore(replay_workbook, makeColumnarData(10));
    const replay_grid = new GridImpl(mountHost(), { workbook: replay_workbook }, replay_store);
    replay_grid.applyTransaction(merge_event.transaction);
    expect(replay_workbook.sheets[0]!.merges).toEqual(workbook.sheets[0]!.merges);
    for (let row = 0; row <= 1; row++) {
      for (let col = 0; col <= 1; col++) {
        const addr = { sheet: "s1", row, col };
        expect(replay_store.getCell(addr).resolved).toBe(store.getCell(addr).resolved);
      }
    }
    expect(workbook.sheets[0]!.merges).toEqual([{ r0: 0, c0: 0, r1: 1, c1: 1 }]);
    grid.undo();
    expect(workbook.sheets[0]!.merges).toEqual([]);
    expect(store.getCell({ sheet: "s1", row: 1, col: 1 }).resolved).toBe(10.5);
    grid.redo();
    expect(workbook.sheets[0]!.merges).toEqual([{ r0: 0, c0: 0, r1: 1, c1: 1 }]);
    expect(store.getCell({ sheet: "s1", row: 1, col: 1 }).resolved).toBeNull();

    grid.setRowHeight(2, 44);
    expect(events.at(-1)?.transaction.patches[0]).toEqual({
      op: "setRowMeta",
      sheet: "s1",
      row: 2,
      meta: { height: 44 },
    });
    expect(workbook.sheets[0]!.rowHeights?.get(2)).toBe(44);
    grid.undo();
    expect(workbook.sheets[0]!.rowHeights?.has(2) ?? false).toBe(false);
    grid.redo();
    expect(workbook.sheets[0]!.rowHeights?.get(2)).toBe(44);

    grid.setFrozen(2, 1);
    expect(events.at(-1)?.transaction.patches[0]).toMatchObject({
      op: "setSheetMeta",
      sheet: "s1",
      patch: { frozenRows: 2, frozenCols: 1 },
    });
    grid.undo();
    expect(workbook.sheets[0]?.frozenRows ?? 0).toBe(0);
    expect(workbook.sheets[0]?.frozenCols ?? 0).toBe(0);
    grid.redo();
    expect(workbook.sheets[0]).toMatchObject({ frozenRows: 2, frozenCols: 1 });

    const rule = {
      range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 9, col: 1 } },
      when: { kind: "greaterThan" as const, value: 10 },
      style: { font: { color: "#ff0000" } },
    };
    grid.setConditionalFormats([rule]);
    expect(workbook.sheets[0]!.conditionalFormats).toEqual([rule]);
    grid.undo();
    expect(workbook.sheets[0]!.conditionalFormats).toEqual([]);
    grid.redo();
    expect(workbook.sheets[0]!.conditionalFormats).toEqual([rule]);

    grid.applyTransaction({
      patches: [
        {
          op: "setNamedRange",
          namedRange: {
            name: "Totals",
            range: {
              sheet: "s1",
              start: { row: 0, col: 1 },
              end: { row: 2, col: 1 },
            },
          },
        },
        {
          op: "setNamedRange",
          namedRange: {
            name: "Totals",
            scope: "s1",
            range: {
              sheet: "s1",
              start: { row: 0, col: 2 },
              end: { row: 2, col: 2 },
            },
          },
        },
      ],
    });
    expect(workbook.namedRanges).toHaveLength(2);
    grid.undo();
    expect(workbook.namedRanges).toEqual([]);
    grid.redo();
    expect(workbook.namedRanges).toHaveLength(2);
    grid.applyTransaction({
      patches: [{ op: "removeNamedRange", name: "Totals", scope: "s1" }],
    });
    expect(workbook.namedRanges).toHaveLength(1);
    grid.undo();
    expect(workbook.namedRanges).toHaveLength(2);

    grid.groupRows(3, 5);
    grid.setGroupCollapsed(3, true);
    expect(workbook.sheets[0]!.rowGroups).toEqual([{ start: 3, end: 5, collapsed: true }]);
    expect(grid.store.viewRowCount("s1")).toBe(7);
    grid.undo();
    expect(workbook.sheets[0]!.rowGroups).toEqual([{ start: 3, end: 5, collapsed: false }]);

    replay_grid.destroy();
    replay_store.dispose();
    grid.destroy();
    store.dispose();
  });

  it("undoes and redoes an added sheet and a rename that rewrites cross-sheet formulas", () => {
    const workbook: Workbook = {
      activeSheet: "summary",
      sheets: [
        {
          id: "source",
          name: "Sales",
          rowCount: 2,
          columns: [{ key: "value", header: "Value", width: 100 }],
        },
        {
          id: "summary",
          name: "Summary",
          rowCount: 2,
          columns: [{ key: "result", header: "Result", width: 100 }],
        },
      ],
    };
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "source", row: 0, col: 0 },
          value: { kind: "literal", value: 4 },
        },
        {
          op: "set",
          addr: { sheet: "summary", row: 0, col: 0 },
          value: { kind: "formula", src: "=Sales!A1+1" },
        },
      ],
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const events: ChangeEvent[] = [];
    grid.on("change", (event) => events.push(event));

    const notes = grid.addSheet({ id: "notes", name: "Notes", rowCount: 3 });
    expect(notes.sheet).toBe("notes");
    expect(workbook.sheets.map((sheet) => sheet.id)).toEqual(["source", "summary", "notes"]);
    expect(events.at(-1)?.transaction.patches[0]?.op).toBe("addSheet");
    grid.undo();
    expect(workbook.sheets.map((sheet) => sheet.id)).toEqual(["source", "summary"]);
    grid.redo();
    expect(workbook.sheets.map((sheet) => sheet.id)).toEqual(["source", "summary", "notes"]);

    grid.renameSheet("source", "Sales Data");
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("='Sales Data'!A1+1");
    grid.undo();
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("=Sales!A1+1");
    grid.redo();
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("='Sales Data'!A1+1");

    grid.destroy();
    store.dispose();
  });

  it("recalculates a 3-D reference when tabs move, are added inside its span, or come back on undo", () => {
    const tab = (id: string, name: string) => ({
      id,
      name,
      rowCount: 1,
      columns: [{ key: "value", header: "Value", width: 100 }],
    });
    const workbook: Workbook = {
      activeSheet: "summary",
      sheets: [
        tab("first", "First"),
        tab("middle", "Middle"),
        tab("last", "Last"),
        tab("summary", "Summary"),
      ],
    };
    const store = new SheetwriteStore(workbook);
    const literal = (sheet: string, value: number) => ({
      op: "set" as const,
      addr: { sheet, row: 0, col: 0 },
      value: { kind: "literal" as const, value },
    });
    store.applyTransaction({
      patches: [
        literal("first", 1),
        literal("middle", 10),
        literal("last", 100),
        {
          op: "set",
          addr: { sheet: "summary", row: 0, col: 0 },
          value: { kind: "formula", src: "=SUM(First:Last!A1)" },
        },
      ],
    });
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const total = () => store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved;
    expect(total()).toBe(111);

    grid.moveSheet("middle", 3);
    expect(total()).toBe(101);
    grid.undo();
    expect(total()).toBe(111);

    // Moving the first endpoint past the last rewrites the formula, as
    // Excel does; undo restores the original text and value.
    const formula = () => store.getFormula({ sheet: "summary", row: 0, col: 0 });
    grid.moveSheet("first", 2);
    expect(formula()).toBe("=SUM(Middle:Last!A1)");
    expect(total()).toBe(110);
    grid.undo();
    expect(formula()).toBe("=SUM(First:Last!A1)");
    expect(total()).toBe(111);
    grid.redo();
    expect(formula()).toBe("=SUM(Middle:Last!A1)");
    grid.undo();

    grid.addSheet({ id: "added", name: "Added", rowCount: 1 });
    store.applyTransaction({ patches: [literal("added", 1000)] });
    expect(total()).toBe(111);
    grid.moveSheet("added", 1);
    expect(total()).toBe(1111);

    grid.removeSheet("middle");
    expect(total()).toBe(1101);
    grid.undo();
    expect(workbook.sheets.map((sheet) => sheet.id)).toEqual([
      "first",
      "added",
      "middle",
      "last",
      "summary",
    ]);
    expect(total()).toBe(1111);
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("=SUM(First:Last!A1)");

    grid.destroy();
    store.dispose();
  });

  it("histories validation, protection, notes, and column visibility", () => {
    const workbook = makeWorkbook(6);
    const store = new SheetwriteStore(workbook, makeColumnarData(6));
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const range = { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 3, col: 0 } };

    expect(
      grid.setValidationRule({
        id: "status",
        range,
        condition: { kind: "list", values: ["Ready", "Blocked"] },
        policy: "reject",
      }).status,
    ).toBe("applied");
    expect(workbook.sheets[0]!.validationRules).toHaveLength(1);
    grid.undo();
    expect(workbook.sheets[0]!.validationRules).toEqual([]);
    grid.redo();
    expect(workbook.sheets[0]!.validationRules).toHaveLength(1);

    grid.setProtectedRange({ id: "locked", ranges: [{ ...range, start: { row: 4, col: 0 } }] });
    expect(workbook.sheets[0]!.protectedRanges).toHaveLength(1);
    grid.undo();
    expect(workbook.sheets[0]!.protectedRanges).toEqual([]);

    const note_addr = { sheet: "s1", row: 2, col: 2 };
    grid.setNote(note_addr, "Check source");
    expect(grid.getNote(note_addr)).toBe("Check source");
    grid.undo();
    expect(grid.getNote(note_addr)).toBeNull();
    grid.redo();
    expect(grid.getNote(note_addr)).toBe("Check source");

    grid.hideColumns([1]);
    expect(grid.hiddenColumns()).toEqual([1]);
    grid.undo();
    expect(grid.hiddenColumns()).toEqual([]);
    grid.actions.hideColumns([2]);
    expect(grid.hiddenColumns()).toEqual([2]);
    grid.actions.showColumns();
    expect(grid.hiddenColumns()).toEqual([]);

    grid.destroy();
    store.dispose();
  });

  it("emits structured mutation rejection events for protected and invalid writes", () => {
    const workbook = makeWorkbook(3);
    workbook.sheets[0]!.validationRules = [
      {
        id: "positive",
        range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 2, col: 1 } },
        condition: { kind: "number", comparison: { operator: "greaterThanOrEqual", value: 0 } },
        policy: "reject",
      },
    ];
    workbook.sheets[0]!.protectedRanges = [
      {
        id: "locked",
        ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 0 } }],
      },
    ];
    const store = new SheetwriteStore(workbook);
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const events: string[][] = [];
    grid.on("mutation-rejected", ({ issues }) => {
      events.push(issues.map((issue) => issue.kind));
    });

    expect(
      grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: "s1", row: 0, col: 0 },
            value: { kind: "literal", value: "x" },
          },
        ],
      }).status,
    ).toBe("rejected");
    expect(
      grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: "s1", row: 0, col: 1 },
            value: { kind: "literal", value: -1 },
          },
        ],
      }).status,
    ).toBe("rejected");
    expect(events).toEqual([["protection"], ["validation"]]);

    grid.setProtectionResolver(() => "allow");
    expect(
      grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: "s1", row: 0, col: 0 },
            value: { kind: "literal", value: "x" },
          },
        ],
      }).status,
    ).toBe("applied");

    grid.destroy();
    store.dispose();
  });

  it("keeps every document metadata action inert in read-only mode", () => {
    const workbook = makeWorkbook(10);
    const existing_merge = { r0: 4, c0: 0, r1: 5, c1: 1 };
    workbook.sheets[0]!.merges = [existing_merge];
    const store = new SheetwriteStore(workbook, makeColumnarData(10));
    const grid = new GridImpl(mountHost(), { workbook, readOnly: true }, store);
    let changes = 0;
    grid.on("change", () => {
      changes += 1;
    });
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
    });

    grid.actions.merge();
    expect(grid.getSelection()).toEqual({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
    });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 5, col: 1 } });
    grid.actions.unmerge();
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 5, col: 1 } });
    grid.setRowHeight(0, 99);
    grid.setFrozen(2, 1);
    grid.groupRows(1, 3);
    grid.hideRows([1]);
    grid.addSheet({ id: "blocked", name: "Blocked" });
    grid.renameSheet("s1", "Blocked");
    grid.removeSheet("s1");
    grid.setValidationRule({
      id: "blocked-rule",
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
      condition: { kind: "list", values: ["x"] },
      policy: "reject",
    });
    grid.setProtectedRange({
      id: "blocked-protection",
      ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } }],
    });
    grid.setNote({ sheet: "s1", row: 0, col: 0 }, "blocked");
    grid.hideColumns([1]);
    grid.setColumnFilter(0, { kind: "contains", text: "blocked" });

    expect(changes).toBe(0);
    expect(workbook.sheets).toHaveLength(1);
    expect(workbook.sheets[0]).toMatchObject({ name: "Sheet 1" });
    expect(workbook.sheets[0]!.merges).toEqual([existing_merge]);
    expect(workbook.sheets[0]!.rowHeights).toBeUndefined();
    expect(workbook.sheets[0]!.frozenRows).toBeUndefined();
    expect(workbook.sheets[0]!.rowGroups).toBeUndefined();
    expect(workbook.sheets[0]!.hiddenRows).toBeUndefined();
    expect(workbook.sheets[0]!.validationRules).toBeUndefined();
    expect(workbook.sheets[0]!.protectedRanges).toBeUndefined();
    expect(workbook.sheets[0]!.notes).toBeUndefined();
    expect(workbook.sheets[0]!.columns[1]!.visible).toBeUndefined();
    expect(workbook.sheets[0]!.filters).toBeUndefined();

    grid.destroy();
    store.dispose();
  });
});

describe("element height cap measurement", () => {
  const stub_document = (
    layout_clamp: number,
    scroll_clamp = Number.POSITIVE_INFINITY,
  ): Document => {
    const client_height = 32;
    const scroller = {
      style: { cssText: "" },
      clientHeight: client_height,
      append: () => {},
      remove: () => {},
      _scrollTop: 0,
      get scrollTop() {
        return this._scrollTop;
      },
      set scrollTop(value: number) {
        // Engines clamp assignments to the real maximum scroll offset.
        this._scrollTop = Math.min(value, Math.max(0, scroll_clamp - client_height));
      },
    };
    const sizer = {
      style: { cssText: "" },
      getBoundingClientRect: () => ({ height: layout_clamp }),
    };
    let calls = 0;
    return {
      body: { append: () => {} },
      createElement: () => (calls++ === 0 ? scroller : sizer),
    } as unknown as Document;
  };

  it("uses the engine's measured clamp minus a safety margin, or a conservative fallback", () => {
    // Chromium at 125% browser zoom clamps near 26.8M CSS px — well below the
    // 33M constant this measurement replaced; trusting the constant left the
    // tail of a 1M-row document unreachable.
    const measured_clamp = 26_843_545.6;
    const cap = measureMaxElementHeight(stub_document(measured_clamp));
    expect(cap).toBeGreaterThan(0);
    expect(cap).toBeLessThan(measured_clamp);
    expect(measureMaxElementHeight(stub_document(measured_clamp / 2))).toBeLessThan(cap);

    // No measurable clamp falls back to a conservative cap.
    const fallback = measureMaxElementHeight(null);
    expect(fallback).toBeGreaterThan(0);
    expect(fallback).toBeLessThan(26_843_545);
    expect(measureMaxElementHeight(stub_document(0, 0))).toBe(fallback);
    expect(measureMaxElementHeight(stub_document(Number.NaN, Number.NaN))).toBe(fallback);
  });
});

describe("undo and redo selection", () => {
  it("selects the cells undo and redo change, as Excel does", () => {
    const workbook = makeWorkbook(20);
    const store = new SheetwriteStore(workbook, makeColumnarData(20));
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const changed = {
      kind: "range" as const,
      range: { sheet: "s1", start: { row: 2, col: 1 }, end: { row: 4, col: 2 } },
    };
    grid.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 2, col: 1 }, value: { kind: "literal", value: 1 } },
        {
          op: "set",
          addr: { sheet: "s1", row: 4, col: 2 },
          value: { kind: "literal", value: "x" },
        },
      ],
    });

    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 15, col: 0 } });
    grid.undo();
    expect(grid.getSelection()).toEqual(changed);
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 15, col: 0 } });
    grid.redo();
    expect(grid.getSelection()).toEqual(changed);

    grid.destroy();
  });

  it("shows the sheet of a change undone or redone on another sheet", () => {
    const workbook = makeWorkbook(20);
    workbook.sheets.push({ ...structuredClone(workbook.sheets[0]!), id: "s2", name: "Summary" });
    const store = new SheetwriteStore(workbook);
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const changed = { kind: "cell" as const, addr: { sheet: "s1", row: 4, col: 2 } };
    grid.applyTransaction({
      patches: [{ op: "set", addr: changed.addr, value: { kind: "literal", value: "Zed" } }],
    });

    grid.setActiveSheet("s2");
    grid.undo();
    expect(grid.getActiveSheet()).toBe("s1");
    expect(grid.getSelection()).toEqual(changed);

    grid.setActiveSheet("s2");
    grid.redo();
    expect(grid.getActiveSheet()).toBe("s1");
    expect(grid.getSelection()).toEqual(changed);

    grid.destroy();
    store.dispose();
  });

  it("selects a sheet's last cell, or A1, and gives the keyboard to a clicked tab's sheet", () => {
    const workbook = makeWorkbook(20);
    workbook.sheets.push({ ...structuredClone(workbook.sheets[0]!), id: "s2", name: "Summary" });
    const store = new SheetwriteStore(workbook);
    const host = mountHost();
    const grid = new GridImpl(host, { workbook }, store);
    const b3 = { kind: "cell" as const, addr: { sheet: "s1", row: 2, col: 1 } };
    grid.setSelection(b3);

    const tab = host.querySelector<HTMLElement>('[role="tab"][data-sheet-id="s2"]');
    if (!tab) throw new Error("the Summary tab must render");
    tab.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    expect(grid.getActiveSheet()).toBe("s2");
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s2", row: 0, col: 0 } });
    expectSame(document.activeElement, host);

    grid.setActiveSheet("s1");
    expect(grid.getSelection()).toEqual(b3);

    grid.destroy();
    store.dispose();
  });

  it("fills a single sheet's tab bar after the first frame, at once when a pointer or focus reaches the grid first", async () => {
    const workbook = makeWorkbook(20);
    const store = new SheetwriteStore(workbook);
    const mount = (config?: { tabs: false }): HTMLDivElement => {
      const host = mountHost();
      grids.push(new GridImpl(host, { workbook, config }, store));
      return host;
    };
    const grids: GridImpl[] = [];
    const painted = mount();
    const pointed = mount();
    const focused = mount();
    const without_tabs = mount({ tabs: false });
    expect(painted.querySelector('[role="tab"]')).toBeNull();

    pointed.dispatchEvent(new Event("pointerover"));
    focused.dispatchEvent(new FocusEvent("focusin"));
    expect(pointed.querySelector('[role="tab"]')).not.toBeNull();
    expect(focused.querySelector('[role="tab"]')).not.toBeNull();

    // The task after the next frame, the one the grid fills its bar in.
    const after_frame = Promise.withResolvers<void>();
    requestAnimationFrame(() => setTimeout(after_frame.resolve, 0));
    await after_frame.promise;
    expect(painted.querySelector('[role="tab"]')).not.toBeNull();
    expect(without_tabs.querySelector(".sheetwrite-tabbar")).toBeNull();

    for (const grid of grids) grid.destroy();
    store.dispose();
  });

  it.each(["spreadsheet", "data-grid"] as const)(
    "opens a %s on an active cell, the saved one or A1, without taking the focus, and saves the one it has",
    (presentation) => {
      const workbook = makeWorkbook(20);
      workbook.sheets.push({
        ...structuredClone(workbook.sheets[0]!),
        id: "s2",
        name: "Summary",
        activeCell: { row: 4, col: 2 },
      });
      const store = new SheetwriteStore(workbook);
      const outside = document.createElement("button");
      document.body.append(outside);
      outside.focus();
      const grid = new GridImpl(mountHost(), { workbook, presentation }, store);

      // Excel always has an active cell, so selection commands work at once.
      expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
      expect(grid.getCommandState("clearFormat").disabled).toBe(false);
      expectSame(document.activeElement, outside);
      grid.setActiveSheet("s2");
      expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s2", row: 4, col: 2 } });

      // A save writes each sheet's active cell, which stays out of the document.
      grid.setSelection({ kind: "cell", addr: { sheet: "s2", row: 7, col: 1 } });
      expect(grid.exportSnapshot().sheets.map((sheet) => sheet.activeCell)).toEqual([
        { row: 0, col: 0 },
        { row: 7, col: 1 },
      ]);
      expect(store.exportSnapshot().sheets.map((sheet) => sheet.activeCell)).toEqual([
        undefined,
        { row: 4, col: 2 },
      ]);
      expect(grid.getCommandState("undo").disabled).toBe(true);

      grid.destroy();
      store.dispose();
      outside.remove();
    },
  );

  // Excel keeps a zoom per sheet, from 10 % to 400 %.
  it("shows each sheet at its own zoom, from 10 % to 400 %, and saves the zoom it was set to", () => {
    const workbook = makeWorkbook(20);
    workbook.sheets.push({
      ...structuredClone(workbook.sheets[0]!),
      id: "s2",
      name: "Summary",
      zoom: 1.25,
    });
    const store = new SheetwriteStore(workbook);
    const grid = new GridImpl(mountHost(), { workbook }, store);

    expect(grid.getZoom()).toBe(1);
    grid.setActiveSheet("s2");
    expect(grid.getZoom()).toBe(1.25);
    grid.setZoom(0.1);
    expect(grid.getZoom()).toBe(0.1);
    grid.setActiveSheet("s1");
    grid.setZoom(4);
    expect(grid.getZoom()).toBe(4);
    grid.setActiveSheet("s2");
    expect(grid.getZoom()).toBe(0.1);

    // A save writes each sheet's zoom, which stays out of the document.
    expect(grid.exportSnapshot().sheets.map((sheet) => sheet.zoom)).toEqual([4, 0.1]);
    expect(store.exportSnapshot().sheets.map((sheet) => sheet.zoom)).toEqual([undefined, 1.25]);
    expect(grid.getCommandState("undo").disabled).toBe(true);

    grid.destroy();
    store.dispose();
  });
});

describe("a sheet named History", () => {
  it("is refused only to a user's rename, so undo gives the name back", () => {
    const workbook = makeWorkbook(5);
    const first = workbook.sheets[0]!;
    workbook.sheets = [
      { ...first, name: "History" },
      { ...first, id: "s2", name: "Notes" },
    ];
    const store = new SheetwriteStore(workbook);
    const grid = new GridImpl(mountHost(), { workbook }, store);
    const names = (): string[] => store.getWorkbook().sheets.map((sheet) => sheet.name);

    expect(grid.renameSheet("s1", "Data").status).toBe("applied");
    expect(grid.renameSheet("s2", "History")).toMatchObject({
      status: "rejected",
      issues: [{ code: "reserved" }],
    });
    grid.undo();
    expect(names()).toEqual(["History", "Notes"]);

    grid.destroy();
    store.dispose();
  });
});

describe("a date format on a number past the calendar", () => {
  /**
   * Goal: a grid shows a date-formatted number too large for any calendar
   * date without failing, as Excel shows it: a cell filled with #. Method:
   * open a grid whose date column holds 1e9 and -1e9, and read the text
   * each cell shows.
   */
  it("opens the grid and fills the cells with #", () => {
    const workbook = makeWorkbook(2);
    workbook.sheets[0]!.columns[1] = {
      key: "amount",
      header: "Amount",
      width: 120,
      numberFormat: "d-mmm-yy",
    };
    const grid = buildGrid(mountHost(), {
      workbook,
      data: { rowCount: 2, columns: { name: ["a", "b"], amount: [1e9, -1e9], city: ["", ""] } },
    });
    try {
      expect(grid.getCellText({ sheet: "s1", row: 0, col: 1 })).toBe("#");
      expect(grid.getCellText({ sheet: "s1", row: 1, col: 1 })).toBe("#");
    } finally {
      grid.destroy();
    }
  });
});
