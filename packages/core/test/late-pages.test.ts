import { afterEach, beforeAll, beforeEach, describe, expect, it, mock, spyOn } from "bun:test";

import { loadEngineFamilies } from "../src/engine.js";
import { buildGrid } from "../src/grid-start.js";
import {
  type DataSource,
  type DataSourcePage,
  type DocumentOp,
  initSheetwrite,
  SheetwriteStore,
} from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { createFormulaBar } from "../src/shell.js";
import { StoreDataEngine } from "../src/store/data-engine.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { transactionStorageRevision } from "../src/transaction-admission.js";
import type { Grid, Range, Transaction, Workbook, WorkbookSnapshot } from "../src/types.js";

const ROWS = 12;
const BOLD_ROW = 4;
const KEYS = ["a", "b", "c"];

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
  mock.restore();
  for (const cleanup of cleanups.splice(0).reverse()) cleanup();
  document.body.replaceChildren();
});

function flush_frames(): void {
  while (pending.size > 0) {
    const callbacks = [...pending.values()];
    pending.clear();
    for (const callback of callbacks) callback(performance.now());
  }
}

function workbook(): Workbook {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80 }));
  const sheets = ["s", "t"].map((id) => ({ id, name: id.toUpperCase(), rowCount: ROWS, columns }));
  return { activeSheet: "s", sheets };
}

function range(r0: number, c0: number, r1: number, c1: number): Range {
  return { sheet: "s", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

function one_cell(row: number, col: number) {
  return { kind: "cell", addr: { sheet: "s", row, col } } as const;
}

/** A key in the grid. */
function press(key: string): void {
  document
    .querySelector('[role="grid"]')!
    .dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}
function shown_cells(store: SheetwriteStore) {
  return Array.from({ length: ROWS }, (_, row) =>
    KEYS.map((_key, col) => {
      const { resolved, style } = store.getCell({ sheet: "s", row, col });
      return { value: resolved, is_bold: style?.font?.bold === true };
    }),
  );
}

/** Loads all cells as they are before any edit; those in `BOLD_ROW` are bold. */
function load_all(store: SheetwriteStore): void {
  const rows = Array.from({ length: ROWS }, (_, row) => {
    const style = { font: { bold: row === BOLD_ROW } };
    const cell = (value: number | string) => ({ value: { kind: "literal", value }, style });
    return { a: cell(row), b: cell(100 + row), c: cell(`t${row}`) };
  });
  const columns = [{ start: 0, end: KEYS.length, keys: KEYS }];
  store.loadPage("s", { start: 0, columns, rows: rows as DataSourcePage["rows"] });
}

function blank_snapshot(): WorkbookSnapshot {
  const store = new SheetwriteStore(workbook());
  const snapshot = store.exportSnapshot();
  store.dispose();
  return snapshot;
}

function new_server(): SheetwriteStore {
  const server = new SheetwriteStore(workbook());
  load_all(server);
  cleanups.push(() => server.dispose());
  return server;
}

/** A grid whose pages hold what the server had when they were asked for, however late they come. */
function open_grid(
  mode: "paged" | "dense",
  saves: "at once" | "late" | "never" = "at once",
  snapshot?: WorkbookSnapshot,
) {
  const server = new_server();
  const requests: string[] = [];
  let answers: Array<{ signal: AbortSignal; send: () => Promise<DataSourcePage> }> = [];
  const datasource: DataSource = {
    capabilities: { columns: "windowed" },
    getRows: ({ sheet, start, end, columns, signal }) => {
      if (sheet === "s") requests.push(`${start}-${end}`);
      const asked = new Set(columns.flatMap(({ keys }) => keys));
      const rows = shown_cells(server)
        .slice(start, end)
        .map((cells) =>
          Object.fromEntries(
            cells
              .map(({ value, is_bold }, col) => {
                const cell = {
                  value: { kind: "literal", value },
                  style: { font: { bold: is_bold } },
                };
                return [KEYS[col]!, cell] as const;
              })
              .filter(([key]) => asked.has(key)),
          ),
        ) as DataSourcePage["rows"];
      const { promise, resolve } = Promise.withResolvers<DataSourcePage>();
      const send = () => {
        resolve({ start, columns, rows });
        return promise;
      };
      answers.push({ signal, send });
      return promise;
    },
  };

  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 600 }, clientHeight: { value: 900 } });
  document.body.appendChild(host);
  const grid = buildGrid(host, {
    ...(snapshot ? { snapshot } : { workbook: workbook() }),
    datasource,
    datasourceStorage: { mode, chunkRows: 16 },
  });
  cleanups.push(() => grid.destroy());
  const { store } = grid;
  if (!(store instanceof SheetwriteStore)) throw new Error("the grid made another store");

  const unsaved: Transaction[] = [];
  const save = () => {
    for (const transaction of unsaved.splice(0)) {
      expect(server.applyTransaction({ patches: transaction.patches }).status).toBe("applied");
      store.acknowledgeOperations(transaction.patches, transactionStorageRevision(transaction));
    }
  };
  store.on("change", ({ source, transaction }) => {
    if (source !== "local") return;
    unsaved.push(transaction);
    if (saves === "at once") save();
  });

  flush_frames();
  const answer = async () => {
    const sent = answers.filter(({ signal }) => !signal.aborted);
    answers = [];
    // The grid waits for these promises too, and since before this line does.
    await Promise.all(sent.map(({ send }) => send()));
    flush_frames();
  };

  return {
    grid,
    server,
    store,
    requests,
    unsaved,
    save,
    answer,
    /** A saved edit of this grid's user. */
    edit: (patch: DocumentOp) =>
      expect(grid.applyTransaction({ patches: [patch] }).status).toBe("applied"),
    /** An edit of someone else, which the server has already. */
    receive: (patch: DocumentOp) => {
      expect(server.applyTransaction({ patches: [patch] }).status).toBe("applied");
      grid.applyRemoteOperations([patch]);
    },
    answer_until_quiet: async () => {
      for (let round = 0; round < 5; round += 1) {
        grid.refresh();
        flush_frames();
        if (answers.length === 0) return;
        await answer();
      }
      throw new Error("the grid never stops asking for its rows");
    },
  };
}

const NEW_VALUE = { kind: "literal", value: 999 } as const;

const saved_edits: Array<[name: string, patch: DocumentOp]> = [
  ["a format", { op: "setRangeStyle", range: range(1, 0, 2, 1), style: { font: { bold: true } } }],
  [
    "a cleared format",
    { op: "clearRange", range: range(4, 0, 4, 1), contents: false, style: true },
  ],
  ["cut cells", { op: "moveCells", range: range(4, 0, 4, 2), to: { sheet: "s", row: 7, col: 0 } }],
];

const typed: DocumentOp = {
  op: "set",
  addr: { sheet: "s", row: BOLD_ROW, col: 0 },
  value: NEW_VALUE,
};

/** What others write into cells that aren't loaded, and what they do after an older page came. */
const edits_of_others: Array<[name: string, writes: DocumentOp, then: DocumentOp | null]> = [
  ["types into it", typed, null],
  [
    "fills some cells",
    {
      op: "setRange",
      range: range(3, 0, 5, 2),
      cells: [
        { rowOffset: 1, colOffset: 0, value: NEW_VALUE },
        { rowOffset: 1, colOffset: 2, value: NEW_VALUE },
      ],
    },
    null,
  ],
  [
    "pastes a block over it",
    {
      op: "setBlock",
      range: range(3, 0, 4, 1),
      block: { rowCount: 2, colCount: 2, values: [1, 2, 3, null] },
    },
    null,
  ],
  [
    "clears what it holds and keeps its format",
    { op: "clearRange", range: range(3, 0, 4, 1), style: false },
    null,
  ],
  [
    "types into it and moves its row",
    typed,
    { op: "moveRows", sheet: "s", from: BOLD_ROW, count: 1, to: 7 },
  ],
  [
    "types into it and cuts it",
    typed,
    { op: "moveCells", range: range(4, 0, 4, 2), to: { sheet: "s", row: 7, col: 0 } },
  ],
  [
    "types into it and sorts its rows",
    typed,
    {
      op: "permuteRows",
      range: range(3, 0, 5, 2),
      encoding: ROW_ORDER_ENCODING,
      order: encodeRowOrder(Uint32Array.from([1, 2, 0])),
    },
  ],
];

/** The cells that show another value than the server holds, except those still loading. */
function wrong_cells(store: SheetwriteStore, server: SheetwriteStore) {
  const held = shown_cells(server);
  return shown_cells(store).flatMap((cells, row) =>
    cells.flatMap(({ value }, col) => {
      const is_loading = store.getCellLoadState({ sheet: "s", row, col }) === "unloaded";
      return is_loading || value === held[row]![col]!.value ? [] : [{ row, col, value }];
    }),
  );
}

type OpenedGrid = ReturnType<typeof open_grid>;

/** Stops the engine during `patch`; gives the message after the restart. */
async function restart(grid: Grid, patch: DocumentOp): Promise<string> {
  const { promise: restarted, resolve } = Promise.withResolvers<string>();
  grid.notify = ({ message }) => {
    resolve(message);
    return { dismiss() {} };
  };
  spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementationOnce(() => {
    throw new WebAssembly.RuntimeError("unreachable");
  });
  expect(() => grid.applyTransaction({ patches: [patch] })).toThrow();
  return restarted;
}

describe.each(["paged", "dense"] as const)("pages that arrive late in a %s sheet", (mode) => {
  it.each(saved_edits)("don't take back %s", async (_name, patch) => {
    const { server, store, answer, edit } = open_grid(mode);
    // The app loads the cells itself while the grid's request is on its way.
    load_all(store);
    edit(patch);
    await answer();

    expect(shown_cells(store)).toEqual(shown_cells(server));
  });

  it.each(saved_edits)(
    "come again after a restart of the engine, with %s",
    async (_name, patch) => {
      const { grid, server, store, answer, answer_until_quiet, edit } = open_grid(mode);
      await loadEngineFamilies(["memory"]);
      await store.keepDocument();
      await answer();
      edit(patch);
      // As the grid does at the next quiet moment.
      if (store.isKeptOutdated) await store.keepDocument();

      expect(await restart(grid, patch)).toContain("The last change wasn't made");
      expect(wrong_cells(store, server)).toEqual([]);
      await answer_until_quiet();

      expect(shown_cells(store)).toEqual(shown_cells(server));
    },
  );

  const refused_edits: typeof saved_edits = [["a typed value", typed], ...saved_edits];
  /** Everything after which the grid no longer knows by itself which rows are loaded. */
  const interruptions: Array<[name: string, run: (opened: OpenedGrid) => unknown]> = [
    [
      "a look at another sheet",
      ({ grid }) => {
        grid.setActiveSheet("t");
        flush_frames();
        grid.setActiveSheet("s");
      },
    ],
    [
      "a row inserted and removed again",
      ({ edit }) => {
        edit({ op: "addRows", sheet: "s", at: ROWS, count: 1 });
        edit({ op: "removeRows", sheet: "s", at: ROWS, count: 1 });
      },
    ],
  ];
  // The server of these tests stops with the engine, so it can save nothing after that.
  const with_restart: typeof interruptions = [
    ...interruptions,
    ["a restart of the engine", ({ grid }) => restart(grid, typed)],
  ];
  it.each(
    refused_edits.flatMap(([edit, patch]) =>
      with_restart.map(([interruption, run]) => ({ edit, patch, interruption, run })),
    ),
  )("leave $edit that the server refused, also after $interruption", async ({ patch, run }) => {
    const opened = open_grid(mode, "never");
    const { store, answer_until_quiet } = opened;
    await answer_until_quiet();
    await loadEngineFamilies(["memory"]);
    await store.keepDocument();
    opened.edit(patch);
    const edited = shown_cells(store);

    await run(opened);
    await answer_until_quiet();

    expect(shown_cells(store)).toEqual(edited);
  });

  it.each(
    (["at once", "late"] as const).flatMap((saves) =>
      interruptions.map(([interruption, run]) => ({ saves, interruption, run })),
    ),
  )("leave a value that the server saves $saves, also after $interruption", async (given) => {
    const opened = open_grid(mode, given.saves);
    const { server, store, save, answer_until_quiet } = opened;
    await answer_until_quiet();
    await loadEngineFamilies(["memory"]);
    await store.keepDocument();
    opened.edit(typed);

    await given.run(opened);
    await answer_until_quiet();
    save();
    await answer_until_quiet();

    expect(shown_cells(store)[BOLD_ROW]![0]!.value).toBe(999);
    expect(shown_cells(store)).toEqual(shown_cells(server));
  });

  it("fill a sheet from a snapshot, whose own cells say nothing of the rows", async () => {
    const saved = new SheetwriteStore(workbook());
    saved.applyTransaction({
      patches: [{ op: "set", addr: { sheet: "s", row: 2, col: 0 }, value: NEW_VALUE }],
    });
    const { grid, server, store, answer_until_quiet, edit } = open_grid(
      mode,
      "never",
      saved.exportSnapshot(),
    );
    saved.dispose();
    await answer_until_quiet();
    expect(shown_cells(store)).toEqual(shown_cells(server));

    edit(typed);
    const edited = shown_cells(store);
    grid.setActiveSheet("t");
    flush_frames();
    grid.setActiveSheet("s");
    await answer_until_quiet();
    expect(shown_cells(store)).toEqual(edited);
  });

  it("leave a value typed into a row that came after the copy, and bring its format", async () => {
    const { grid, store, answer_until_quiet, edit } = open_grid(mode, "never");
    await loadEngineFamilies(["memory"]);
    await store.keepDocument();
    await answer_until_quiet();
    edit(typed);
    // Paged storage takes nothing from a page for an unsaved cell, so its format comes after the save.
    const seen = () =>
      mode === "dense"
        ? shown_cells(store)
        : shown_cells(store).map((row) => row.map(({ value }) => value));
    const edited = seen();

    expect(await restart(grid, typed)).toContain("The last change wasn't made");
    await answer_until_quiet();

    expect(seen()).toEqual(edited);
  });

  it("aren't cut or sorted while they are blank after a restart, which says so", async () => {
    const { grid, server, store, answer_until_quiet, edit } = open_grid(mode, "never");
    await loadEngineFamilies(["memory"]);
    await store.keepDocument();
    await answer_until_quiet();
    edit(saved_edits[2]![1]);
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => {});

    expect(await restart(grid, typed)).toContain("The last 2 changes weren't made");
    // Nobody made a mistake, so an app's error handler hears nothing.
    expect(report_error).not.toHaveBeenCalled();
    await answer_until_quiet();

    expect(shown_cells(store)).toEqual(shown_cells(server));
  });

  it.each(with_restart)("are asked for once, also after %s", async (_name, run) => {
    for (const snapshot of [undefined, blank_snapshot()]) {
      const opened = open_grid(mode, "at once", snapshot);
      await opened.answer_until_quiet();
      await loadEngineFamilies(["memory"]);
      await opened.store.keepDocument();
      const asked = [...opened.requests];
      expect(asked).toEqual([`0-${ROWS}`]);

      await run(opened);
      await opened.answer_until_quiet();

      expect(opened.requests).toEqual(asked);
      await initSheetwrite();
    }
  });

  it("leave an edit in rows of which only some are there", async () => {
    const { grid, store, answer_until_quiet, edit } = open_grid(mode, "never");
    // The app has loaded two of three columns, down to the edited row.
    const row = { a: "x", b: "y" } as DataSourcePage["rows"][number];
    const columns = [{ start: 0, end: 2, keys: ["a", "b"] }];
    store.loadPage("s", { start: 0, columns, rows: Array.from({ length: 5 }, () => row) });
    edit({ op: "set", addr: { sheet: "s", row: 4, col: 0 }, value: NEW_VALUE });

    grid.setActiveSheet("t");
    grid.setActiveSheet("s");
    await answer_until_quiet();

    const edited = shown_cells(store)[4]!;
    expect([edited[0]!.value, edited[2]!.value]).toEqual([999, "t4"]);
    expect(shown_cells(store)[5]!.map(({ value }) => value)).toEqual([5, 105, "t5"]);
  });

  it.each(edits_of_others)(
    "never show an old value, and bring the format, when someone %s",
    async (_name, writes, then) => {
      const { server, store, answer, answer_until_quiet, receive } = open_grid(mode);
      receive(writes);
      await answer();
      expect(wrong_cells(store, server)).toEqual([]);

      if (then) receive(then);
      await answer_until_quiet();

      expect(shown_cells(store)).toEqual(shown_cells(server));
    },
  );
});

it("a restart of the engine leaves a paged sheet with its unsaved edits, and only those", async () => {
  const { grid, store, unsaved, answer_until_quiet, edit, receive } = open_grid("paged", "late");
  await answer_until_quiet();
  await loadEngineFamilies(["memory"]);
  const type = (row: number, value: string): DocumentOp => ({
    op: "set",
    addr: { sheet: "s", row, col: 0 },
    value: { kind: "literal", value },
  });
  edit(type(0, "before the copy"));
  await store.keepDocument();
  // It counts as an edit, but there is nothing of it to repeat.
  expect(grid.applyTransaction({ patches: [type(ROWS, "outside")] }).status).toBe("noop");
  edit(type(1, "after it"));
  receive(type(2, "from somebody else"));
  edit(type(3, "taken back"));
  grid.undo();
  grid.redo();

  await restart(grid, typed);
  const older = unsaved.splice(0);
  edit(type(5, "newer"));
  // The server confirms the older edits only now, and then sends all rows.
  for (const transaction of older) {
    store.acknowledgeOperations(transaction.patches, transactionStorageRevision(transaction));
  }
  const columns = [{ start: 0, end: 1, keys: ["a"] }];
  const row = { a: "from the server" } as DataSourcePage["rows"][number];
  store.loadPage("s", { start: 0, columns, rows: Array.from({ length: 6 }, () => row) });

  const shown = shown_cells(store).slice(0, 6);
  expect(shown.map(([first]) => first!.value === "from the server")).toEqual([
    true,
    true,
    true,
    true,
    true,
    false,
  ]);
});

it("edits that were saved before the engine stopped give way to newer values of the server", async () => {
  const { grid, store, unsaved, save, answer_until_quiet, edit } = open_grid("paged", "late");
  await answer_until_quiet();
  await loadEngineFamilies(["memory"]);
  const type = (row: number): DocumentOp => ({ ...typed, addr: { sheet: "s", row, col: 0 } });
  edit(type(0));
  await store.keepDocument();
  save();
  edit(type(1));
  save();
  edit(type(2));
  expect(unsaved).toHaveLength(1);

  await restart(grid, typed);
  const columns = [{ start: 0, end: 1, keys: ["a"] }];
  const row = { a: "newer" } as DataSourcePage["rows"][number];
  store.loadPage("s", { start: 0, columns, rows: Array.from({ length: 3 }, () => row) });

  const shown = shown_cells(store).slice(0, 3);
  expect(shown.map(([first]) => first!.value)).toEqual(["newer", "newer", 999]);
});

it("a late save of a change that a restart left out doesn't confirm a newer edit", async () => {
  const { grid, store, unsaved, answer_until_quiet, edit } = open_grid("paged", "late");
  await answer_until_quiet();
  await loadEngineFamilies(["memory"]);
  await store.keepDocument();
  const set = (value: string): DocumentOp => ({ ...typed, value: { kind: "literal", value } });
  edit(set("bad"));
  const { applyPatches: apply_patches } = StoreDataEngine.prototype;
  spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(function (
    this: StoreDataEngine,
    ...given
  ) {
    if (JSON.stringify(given[0]).includes("bad")) throw new Error("refused");
    return Reflect.apply(apply_patches, this, given);
  });
  spyOn(globalThis, "reportError").mockImplementation(() => {});

  await restart(grid, typed);
  const [left_out] = unsaved.splice(0);
  edit(set("newer"));
  store.acknowledgeOperations(left_out!.patches, transactionStorageRevision(left_out!));
  const columns = [{ start: 0, end: 1, keys: ["a"] }];
  const row = { a: "from the server" } as DataSourcePage["rows"][number];
  store.loadPage("s", { start: 0, columns, rows: Array.from({ length: ROWS }, () => row) });

  expect(shown_cells(store)[BOLD_ROW]![0]!.value).toBe("newer");
});

it.each(["dense", "paged"] as const)(
  "a %s sheet opens a cell for editing only once its value is there",
  async (mode) => {
    const { grid, answer } = open_grid(mode);
    const opened: string[] = [];
    grid.on("edit-begin", () => opened.push("edit"));
    grid.setSelection({ kind: "cell", addr: { sheet: "s", row: 2, col: 1 } });
    const { field, destroy } = createFormulaBar(document.body, grid, {});
    cleanups.push(destroy);

    // F2, and the letter he wants to add.
    grid.beginEdit(2, 1);
    grid.beginEdit(2, 1, "x");
    expect(opened).toEqual([]);
    expect(grid.getActiveCellInput()).toMatchObject({ text: "", isLoading: true });
    expect([field.value, field.readOnly]).toEqual(["", true]);
    const type_in_bar = () =>
      field.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Backspace", bubbles: true, cancelable: true }),
      );
    expect(type_in_bar()).toBe(false);

    // The rest of what he types, in the cell and in the bar, isn't taken for a new entry.
    await answer();
    grid.beginEdit(2, 1, "y");
    expect(opened).toEqual([]);
    expect([field.value, field.readOnly]).toEqual(["102", true]);
    field.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    expect(field.readOnly).toBe(false);

    grid.beginEdit(2, 1);
    expect(opened).toEqual(["edit"]);
    expect(document.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor")?.value).toBe(
      "102",
    );
    expect(grid.getActiveCellInput()).toMatchObject({ text: "102", isLoading: false });
  },
);

it.each([
  ["another cell", (grid: Grid) => grid.setSelection(one_cell(3, 1)), 3],
  ["Escape", () => press("Escape"), 2],
] as const)(
  "after a refused F2, a letter is a new entry again with %s",
  async (_name, ends, row) => {
    const { grid, answer } = open_grid("dense");
    const opened: number[] = [];
    grid.on("edit-begin", ({ addr }) => opened.push(addr.row));
    grid.setSelection(one_cell(2, 1));
    press("F2");
    await answer();
    press("x");
    expect(opened).toEqual([]);
    expect(document.body.textContent).toContain("B3 has loaded. Open it again to edit it.");

    ends(grid);
    press("x");
    expect(opened).toEqual([row]);
  },
);

it("a dense sheet leaves an unsaved value that someone moves together with rows that aren't there", async () => {
  const { store, answer, answer_until_quiet, edit, receive } = open_grid("dense", "never");
  const row = { a: "x", b: "y", c: "z" } as DataSourcePage["rows"][number];
  store.loadPage("s", { start: 4, columns: [{ start: 0, end: 3, keys: KEYS }], rows: [row] });
  edit(typed);
  receive({ op: "moveCells", range: range(3, 0, 5, 2), to: { sheet: "s", row: 7, col: 0 } });
  await answer();
  await answer_until_quiet();

  expect(shown_cells(store)[8]![0]!.value).toBe(999);
});
