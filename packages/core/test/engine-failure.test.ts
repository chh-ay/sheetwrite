import { afterEach, beforeAll, beforeEach, describe, expect, it, mock, spyOn } from "bun:test";

import { families } from "@sheetwrite/wasm";

import { parseCellEntry } from "../src/cell-input.js";
import { releaseEngineMemory } from "../src/engine-memory.js";
import { getEngine, loadEngineFamilies } from "../src/engine.js";
import { SheetwriteError } from "../src/errors.js";
import { formulaTokens } from "../src/formula-syntax.js";
import { buildGrid } from "../src/grid-start.js";
import { GridImpl, initSheetwrite, isSheetwriteReady } from "../src/grid.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { SheetwriteStore } from "../src/store.js";
import { StoreDataEngine } from "../src/store/data-engine.js";
import { SyncCoordinator } from "../src/sync.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, GridEvents } from "../src/types.js";
import { XlsxFile } from "../src/xlsx-file.js";
import { makeColumnarData, makeWorkbook, mountHost } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(async () => {
  mock.restore();
  restore_stubs();
  // Every test leaves a running engine behind, whether or not it stopped one.
  await initSheetwrite();
});

function mount_grid(store?: SheetwriteStore): GridImpl {
  return new GridImpl(mountHost(), { workbook: makeWorkbook(5), data: makeColumnarData(5) }, store);
}

function set_text(text: string): DocumentOp {
  return {
    op: "set",
    addr: { sheet: "s1", row: 0, col: 0 },
    value: { kind: "literal", value: text },
  };
}

/**
 * After a real trap the cell store's borrow flag stays set, so every later
 * call into it throws. This stand-in does the same for every member read.
 */
const STUCK_CELL_STORE = new Proxy(
  {},
  {
    get() {
      throw new Error("recursive use of an object detected which would lead to unsafe aliasing");
    },
  },
);

function poison(engine: StoreDataEngine): void {
  Reflect.set(engine, "wasm", STUCK_CELL_STORE);
  for (const reader of [Reflect.get(engine, "view"), Reflect.get(engine, "window_reader")]) {
    const replace_engine: unknown = Reflect.get(reader, "replaceEngine");
    if (typeof replace_engine !== "function") throw new Error("Engine reader shape changed");
    Reflect.apply(replace_engine, reader, [STUCK_CELL_STORE]);
  }
}

/** Trap the way the engine does: the store stays stuck after the call. */
function trap_and_poison(this: StoreDataEngine): never {
  poison(this);
  throw new WebAssembly.RuntimeError("unreachable");
}

function trap(): never {
  throw new WebAssembly.RuntimeError("unreachable");
}

function caught(run: () => unknown): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }

  throw new Error("Expected the call to throw");
}

function expect_engine_failed(error: unknown): SheetwriteError {
  if (!(error instanceof SheetwriteError)) {
    throw new Error(`Expected a SheetwriteError, got ${String(error)}`);
  }

  expect(error.code).toBe("engine-failed");
  expect(error.operation).toBe("engine");
  return error;
}

/** Stop the running engine through a trap in `store`'s next edit. */
function stop_through(
  store: { applyTransaction: SheetwriteStore["applyTransaction"] },
  patch = set_text("lost"),
): unknown {
  const apply_patches = spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(
    trap_and_poison,
  );
  try {
    return caught(() => store.applyTransaction({ patches: [patch] }));
  } finally {
    apply_patches.mockRestore();
  }
}

/** What the browsers throw when their stack runs out inside the engine. */
function out_of_stack(name: string, message: string, stack: string): Error {
  return Object.assign(new RangeError(message), { name, stack });
}

const STOPS: [string, Error][] = [
  ["a trap", new WebAssembly.RuntimeError("unreachable")],
  [
    "Chromium's stack",
    out_of_stack(
      "RangeError",
      "Maximum call stack size exceeded",
      "RangeError: Maximum call stack size exceeded\n    at wasm://wasm/2f834b82:wasm-function[0]:0x1f",
    ),
  ],
  [
    "Firefox's stack",
    out_of_stack(
      "InternalError",
      "too much recursion",
      "@engine.js > WebAssembly.Module:wasm-function[0]:0x1f",
    ),
  ],
  [
    "WebKit's stack",
    out_of_stack(
      "RangeError",
      "Maximum call stack size exceeded.",
      "0@wasm-function[0]\n0@wasm-function[0]",
    ),
  ],
];

/** From now on every change that holds `text` fails with `by`, which stops the engine unless it `goes_on`. */
function fail_at_every(text: string, by: Error = STOPS[0]![1], goes_on = false): void {
  const { applyPatches: apply_patches } = StoreDataEngine.prototype;
  spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(function (
    this: StoreDataEngine,
    ...given
  ) {
    if (!JSON.stringify(given[0]).includes(text)) return Reflect.apply(apply_patches, this, given);
    if (!goes_on) poison(this);
    throw by;
  });
}

const text_at = (grid: GridImpl, row: number) =>
  grid.store.getCell({ sheet: "s1", row, col: 0 }).resolved;

/** The next notice of the grid that holds `words`. Every way through a restart ends with one. */
function notice_with(grid: GridImpl, words: string): Promise<string> {
  const { promise, resolve } = Promise.withResolvers<string>();
  const notify = grid.notify.bind(grid);
  spyOn(grid, "notify").mockImplementation((options) => {
    if (options.message.includes(words)) resolve(options.message);
    return notify(options);
  });
  return promise;
}

/** A grid whose document is kept, as every grid does by itself a second after its first paint. */
async function mount_kept_grid(): Promise<{ grid: GridImpl; store: SheetwriteStore }> {
  const grid = mount_grid();
  const store = grid.store as SheetwriteStore;
  await loadEngineFamilies(["memory"]);
  await store.keepDocument();
  return { grid, store };
}

describe("restart after an engine failure", () => {
  it("keeps every change but the one that was being made", async () => {
    const { grid } = await mount_kept_grid();
    const range = { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 1 } };
    grid.applyTransaction({ patches: [set_text("kept")] });
    grid.setSelection({ kind: "range", range });
    const failures: Array<GridEvents["engine-failed"]> = [];
    grid.on("engine-failed", (event) => failures.push(event));

    const notice = notice_with(grid, "had to restart");
    stop_through(grid);

    expect(await notice).toContain("The last change wasn't made: “lost” in A1.");
    expect(failures[0]?.change?.patches).toEqual([set_text("lost")]);
    expect(text_at(grid, 0)).toBe("kept");
    expect(grid.getSelection()).toMatchObject({ kind: "range", range });
    expect(grid.applyTransaction({ patches: [set_text("after")] }).status).toBe("applied");
    expect(text_at(grid, 0)).toBe("after");
    grid.destroy();
  });

  const FAILURES: [string, Error, boolean][] = [
    ...STOPS.map(([name, by]): [string, Error, boolean] => [name, by, false]),
    ["a refusal", new Error("refused"), true],
  ];
  it.each(FAILURES)("leaves out a change that fails again, by %s", async (_, by, goes_on) => {
    const { grid } = await mount_kept_grid();
    for (const text of ["first", "bad", "third"]) {
      grid.applyTransaction({ patches: [set_text(text)] });
    }
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => {});
    const restarts: Array<GridEvents["engine-restarted"]> = [];
    grid.on("engine-restarted", (event) => restarts.push(event));

    const notice = notice_with(grid, "had to restart");
    stop_through(grid);
    fail_at_every("bad", by, goes_on);
    await notice;

    expect(restarts.map(({ notMade }) => notMade.map(({ patches }) => patches))).toEqual([
      [[set_text("bad")], [set_text("third")]],
    ]);
    expect(text_at(grid, 0)).toBe("first");
    // Whoever watches the page's errors learns why, once.
    expect(report_error).toHaveBeenCalledTimes(1);
    grid.destroy();
  });

  const cells = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } };
  const NAMED: [string, DocumentOp][] = [
    ["Clear in A1:A4", { op: "clearRange", range: cells }],
    [
      "Sort in A1:A4",
      {
        op: "permuteRows",
        range: cells,
        encoding: ROW_ORDER_ENCODING,
        order: encodeRowOrder(Uint32Array.from([3, 2, 1, 0])),
      },
    ],
    ["Rename Sheet", { op: "renameSheet", sheet: "s1", name: "Costs" }],
    ["“why” in A2", { op: "setNote", addr: { sheet: "s1", row: 1, col: 0 }, text: "why" }],
  ];
  it.each(NAMED)("says which change is missing: %s", async (name, patch) => {
    const { grid } = await mount_kept_grid();

    const notice = notice_with(grid, "had to restart");
    stop_through(grid.store as SheetwriteStore, patch);

    expect(await notice).toContain(`The last change wasn't made: ${name}.`);
    grid.destroy();
  });

  it("shows two messages only when they say different things", async () => {
    const { grid } = await mount_kept_grid();
    const { notify } = grid;
    const shown: string[] = [];
    for (const text of ["lost", "lost", "also lost"]) {
      const { promise, resolve } = Promise.withResolvers<void>();
      grid.notify = (options) => {
        const notice = Reflect.apply(notify, grid, [options]);
        shown.push(options.message);
        resolve();
        return {
          dismiss: () => {
            shown.splice(shown.indexOf(options.message), 1);
            notice.dismiss();
          },
        };
      };
      stop_through(grid, set_text(text));
      await promise;
    }

    expect(shown.map((message) => /“.*”/.exec(message)?.[0])).toEqual(["“lost”", "“also lost”"]);
    grid.destroy();
  });

  it("stops the sync when changes are left out, until the document is loaded again", async () => {
    const { grid, store } = await mount_kept_grid();
    spyOn(globalThis, "reportError").mockImplementation(() => {});
    const reloads: string[] = [];
    const never_answers = {
      load: () => new Promise<never>(() => {}),
      commit: () => new Promise<never>(() => {}),
    };
    const sync = new SyncCoordinator(grid, never_answers, { documentId: "d", serverVersion: 0 });
    sync.on(({ type }) => type.startsWith("reload") && reloads.push(type));
    for (const text of ["first", "second", "bad", "fourth", "fifth"]) {
      grid.applyTransaction({ patches: [set_text(text)] });
    }

    const notice = notice_with(grid, "had to restart");
    stop_through(grid);
    fail_at_every("bad");
    await notice;
    mock.restore();
    await sync.applyVersionedOperation({
      version: 1,
      operations: [set_text("from somebody else")],
    });

    expect(reloads).toEqual(["reload-required"]);
    expect(text_at(grid, 0)).toBe("second");
    expect(grid.applyTransaction({ patches: [set_text("on top")] }).status).not.toBe("applied");
    // What was typed after the bad change isn't lost: it still waits for the server.
    expect(sync.pendingCount).toBe(5);

    await sync.resumeAfterReload({ ...store.exportSnapshot(), version: 6 });
    expect(grid.applyTransaction({ patches: [set_text("after")] }).status).toBe("applied");
    sync.destroy();
    grid.destroy();
  });

  it("asks for the document again when a change of others met the stopped engine", async () => {
    const { grid, store } = await mount_kept_grid();
    const reloads: number[] = [];
    const never_answers = {
      load: () => new Promise<never>(() => {}),
      commit: () => new Promise<never>(() => {}),
    };
    const sync = new SyncCoordinator(grid, never_answers, { documentId: "d", serverVersion: 0 });
    sync.on((event) => {
      if (event.type === "reload-required") reloads.push(event.receivedVersion);
    });
    const receive = (version: number) =>
      sync.applyVersionedOperation({ version, operations: [set_text(`theirs ${version}`)] });

    const notice = notice_with(grid, "had to restart");
    const apply_patches = spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(
      trap_and_poison,
    );
    await receive(1);
    apply_patches.mockRestore();
    // This one comes while the new engine starts.
    await receive(1);

    // Nobody here made that change, so nobody is told that theirs is lost.
    expect(await notice).toContain("If your last change is missing");
    expect(reloads).toEqual([1]);

    await sync.resumeAfterReload({ ...store.exportSnapshot(), version: 1 });
    await receive(2);
    expect(text_at(grid, 0)).toBe("theirs 2");
    sync.destroy();
    grid.destroy();
  });

  /** The engine really stops right after the `nth` call into it from now on. */
  function stop_after_call(nth: number): { readonly isDone: boolean; restore(): void } {
    const { prototype } = getEngine().CellStore;
    const methods = Object.getOwnPropertyDescriptors(prototype) as Record<
      string,
      PropertyDescriptor
    >;
    // It lies past the end of the engine's memory.
    const nowhere = Object.assign(Object.create(prototype), { __wbg_ptr: 0x7fff_fff0 });
    let calls = 0;
    for (const [name, method] of Object.entries(methods)) {
      const { value: call } = method;
      if (typeof call !== "function" || ["constructor", "free"].includes(name)) continue;
      Object.defineProperty(prototype, name, {
        ...method,
        value(this: unknown, ...given: unknown[]) {
          const result: unknown = Reflect.apply(call, this, given);
          calls += 1;
          if (calls === nth) nowhere.getCell(0, 0, 0);
          return result;
        },
      });
    }
    return {
      get isDone() {
        return calls >= nth;
      },
      restore: () => void Object.defineProperties(prototype, methods),
    };
  }

  it.each(["this person", "somebody else"])(
    "never shows a change of %s that is neither saved nor asked for again",
    async (who) => {
      const outcomes = new Set<boolean>();
      for (let nth = 1; ; nth++) {
        const { grid } = await mount_kept_grid();
        const never_answers = {
          load: () => new Promise<never>(() => {}),
          commit: () => new Promise<never>(() => {}),
        };
        const sync = new SyncCoordinator(grid, never_answers, {
          documentId: "d",
          serverVersion: 0,
        });
        let is_asked_again = false;
        sync.on(({ type }) => {
          is_asked_again ||= type === "reload-required";
        });
        const told = mock((_event: unknown) => {});
        grid.store.on("change", told);

        const notice = notice_with(grid, "had to restart");
        const stop = stop_after_call(nth);
        try {
          if (who === "this person") grid.applyTransaction({ patches: [set_text("new")] });
          else await sync.applyVersionedOperation({ version: 1, operations: [set_text("new")] });
        } catch (error) {
          expect_engine_failed(error);
        } finally {
          stop.restore();
        }
        if (stop.isDone) {
          await notice;
          const is_shown = text_at(grid, 0) === "new";
          const is_known = who === "this person" ? sync.pendingCount === 1 : !is_asked_again;
          expect([is_known, told.mock.calls.length === 1], `stop after call ${nth}`).toEqual([
            is_shown,
            is_shown,
          ]);
          outcomes.add(is_shown);
        }
        sync.destroy();
        grid.destroy();
        if (!stop.isDone) break;
      }
      // Some stops come before the change is made, and some after it.
      expect(outcomes).toEqual(new Set([false, true]));
    },
  );

  it("keeps what was typed into columns that the app added after the copy", async () => {
    const { grid, store } = await mount_kept_grid();
    const { columns } = store.getWorkbook().sheets[0]!;
    store.ensureColumns("s1", [...columns, { key: "added", header: "Added", width: 80 }]);
    const set_in_column = (col: number, text: string): DocumentOp => ({
      op: "set",
      addr: { sheet: "s1", row: 0, col },
      value: { kind: "literal", value: text },
    });
    for (const patch of [set_in_column(3, "in the added column"), set_in_column(0, "after it")]) {
      expect(grid.applyTransaction({ patches: [patch] }).status).toBe("applied");
    }

    const notice = notice_with(grid, "had to restart");
    stop_through(grid);

    expect(await notice).toContain("The last change wasn't made: “lost”");
    expect(store.getCell({ sheet: "s1", row: 0, col: 3 }).resolved).toBe("in the added column");
    expect(text_at(grid, 0)).toBe("after it");
    grid.destroy();
  });

  it("goes on saving when the workbook can't be made again", async () => {
    const grid = mount_grid();
    const commits: string[] = [];
    let version = 0;
    const server = {
      load: () => new Promise<never>(() => {}),
      commit: async (request: { clientMutationId: string }) => {
        commits.push(request.clientMutationId);
        version += 1;
        return { status: "applied", version, clientMutationId: request.clientMutationId } as const;
      },
    };
    const sync = new SyncCoordinator(grid, server, { documentId: "d", serverVersion: 0 });
    for (const text of ["first", "second", "third"]) {
      grid.applyTransaction({ patches: [set_text(text)] });
    }
    const notice = notice_with(grid, "can't go on");
    stop_through(grid);
    await notice;
    await sync.flush();

    expect(commits).toHaveLength(3);
    expect(sync.pendingCount).toBe(0);
    sync.destroy();
    grid.destroy();
  });

  it("makes one new workbook for all grids of a store, also for one that comes later", async () => {
    const { grid, store } = await mount_kept_grid();
    const second = mount_grid(store);
    for (const text of ["first", "bad"]) grid.applyTransaction({ patches: [set_text(text)] });
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => {});
    const notices = [grid, second].map((each) => notice_with(each, "had to restart"));
    stop_through(grid);
    fail_at_every("bad");

    for (const message of await Promise.all(notices)) {
      expect(message).toContain("The last 2 changes weren't made: “bad” in A1; “lost” in A1");
    }
    expect(report_error).toHaveBeenCalledTimes(1);

    const third = mount_grid(store);
    const failed = mock(() => {});
    third.on("engine-failed", failed);
    await Promise.resolve();
    expect(failed).not.toHaveBeenCalled();
    expect(third.applyTransaction({ patches: [set_text("after")] }).status).toBe("applied");
    for (const each of [grid, second, third]) each.destroy();
  });

  it("doesn't name a change that failed long before the engine stopped", async () => {
    const { grid } = await mount_kept_grid();
    // So that the next picture reads the cells.
    grid.applyTransaction({ patches: [set_text("typed")] });
    const apply = spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(() => {
      throw new Error("refused");
    });
    caught(() => grid.applyTransaction({ patches: [set_text("refused")] }));
    apply.mockRestore();
    const read = spyOn(SheetwriteStore.prototype, "getVisibleWindow").mockImplementation(trap);
    grid.on("engine-failed", () => read.mockRestore());

    const notice = notice_with(grid, "had to restart");
    grid.refresh();

    expect(await notice).toContain("If your last change is missing");
    grid.destroy();
  });

  it("makes no workbook for a grid that the app destroys when it hears of the stop", async () => {
    const { grid, store } = await mount_kept_grid();
    const restart = spyOn(store, "restart");
    const failed = Promise.withResolvers<void>();
    grid.on("engine-failed", () => {
      grid.destroy();
      failed.resolve();
    });
    stop_through(grid);
    await failed.promise;
    await import("../src/engine-restart.js");
    await Promise.resolve();

    expect(restart).not.toHaveBeenCalled();
  });

  it("copies the document in the end when it never stops changing", async () => {
    await loadEngineFamilies(["memory"]);
    const store = new SheetwriteStore(makeWorkbook(5), makeColumnarData(5));
    let now = 0;
    // Every look at the clock ends a turn.
    spyOn(performance, "now").mockImplementation(() => (now += 1000));
    let tries = 0;
    for (; !store.isKept && tries < 100; tries++) {
      const copied = store.keepDocument();
      store.applyTransaction({ patches: [set_text(`feed ${tries}`)] });
      await copied;
    }

    expect(tries).toBeGreaterThan(1);
    expect(store.isKept).toBe(true);
    store.dispose();
  });

  it("keeps the notes from before and between two restarts", async () => {
    const { grid } = await mount_kept_grid();
    const notes = ["before", "between", "after"];
    const place_of = (row: number) => ({ sheet: "s1", row, col: 0 });

    grid.setNote(place_of(0), "before");
    for (const row of [1, 2]) {
      const notice = notice_with(grid, "had to restart");
      stop_through(grid);
      await notice;
      grid.setNote(place_of(row), notes[row]!);
    }

    expect(notes.map((_, row) => grid.getNote(place_of(row)))).toEqual(notes);
    grid.destroy();
  });

  it("shows the document from before when the engine stops while another one opens", async () => {
    const { grid, store } = await mount_kept_grid();
    grid.applyTransaction({ patches: [set_text("typed")] });
    const other = store.exportSnapshot();
    const engine = getEngine();
    spyOn(StoreDataEngine.prototype, "hydrateSnapshot").mockImplementationOnce(() => {
      spyOn(engine, "firstPanic").mockReturnValue("a row was read above, at cells.rs:1");
      trap();
    });

    const notice = notice_with(grid, "had to restart");
    const failure = await grid.importWorkbook(other).catch((error: unknown) => error);

    expect(expect_engine_failed(failure).cause).toMatchObject({
      message: "a row was read above, at cells.rs:1",
    });
    expect(await notice).toContain("If your last change is missing, make it again");
    expect(text_at(grid, 0)).toBe("typed");
    grid.destroy();
  });

  it("keeps an open cell editor with its text, and stores it in the new engine", async () => {
    const { grid } = await mount_kept_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 0 } });
    grid.beginEdit(2, 0, "half");
    // A change of somebody else, so that the next picture reads the cells.
    grid.applyRemoteOperations([set_text("typed")]);
    const editor = () => document.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor")!;
    const press_enter = () =>
      editor().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    const read = spyOn(SheetwriteStore.prototype, "getVisibleWindow").mockImplementation(trap);

    const failed = Promise.withResolvers<void>();
    grid.on("engine-failed", () => {
      read.mockRestore();
      failed.resolve();
    });
    const notice = notice_with(grid, "had to restart");
    grid.refresh();
    await failed.promise;
    // Somebody goes on typing while the new engine starts, and even presses Enter.
    editor().value = "half done";
    editor().dispatchEvent(new InputEvent("input", { bubbles: true }));
    press_enter();
    await notice;

    expect(editor().value).toBe("half done");
    expect(document.activeElement).toBe(editor());
    press_enter();
    expect(text_at(grid, 2)).toBe("half done");
    grid.destroy();
  });

  it("restarts after a stop that whoever called the engine doesn't handle", async () => {
    const { grid } = await mount_kept_grid();
    grid.applyTransaction({ patches: [set_text("typed")] });
    const failures: Array<GridEvents["engine-failed"]> = [];
    grid.on("engine-failed", (event) => failures.push(event));
    const { CellStore } = getEngine();
    // It lies past the end of the engine's memory, so the engine really stops at it.
    const nowhere = Object.assign(Object.create(CellStore.prototype), { __wbg_ptr: 0x7fff_fff0 });

    const notice = notice_with(grid, "had to restart");
    const error = caught(() => nowhere.getCell(0, 0, 0));

    expect(await notice).toContain("If your last change is missing, make it again");
    expect(failures.map((event) => event.error.cause)).toEqual([error]);
    expect(text_at(grid, 0)).toBe("typed");
    expect(grid.applyTransaction({ patches: [set_text("after")] }).status).toBe("applied");
    grid.destroy();
  });

  it("keeps the document after the next change when the code for it didn't load", async () => {
    const { setTimeout: set_timeout } = window;
    spyOn(window, "setTimeout").mockImplementation(((run: () => void) =>
      set_timeout(run, 0)) as typeof window.setTimeout);
    const { load } = families;
    let is_missing = true;
    spyOn(families, "load").mockImplementation((names) =>
      is_missing && names.includes("memory") ? Promise.reject(new Error("404")) : load(names),
    );
    const told = Promise.withResolvers<void>();
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => told.resolve());
    const grid = mount_grid();
    const store = grid.store as SheetwriteStore;
    const kept = Promise.withResolvers<void>();
    const keep_document = store.keepDocument.bind(store);
    spyOn(store, "keepDocument").mockImplementation(() => keep_document().then(kept.resolve));

    grid.applyTransaction({ patches: [set_text("before")] });
    await told.promise;
    expect(text_at(grid, 0)).toBe("before");
    is_missing = false;
    grid.setNote({ sheet: "s1", row: 1, col: 0 }, "after");
    await kept.promise;
    const notice = notice_with(grid, "had to restart");
    stop_through(grid);
    await notice;

    expect(text_at(grid, 0)).toBe("before");
    expect(grid.getNote({ sheet: "s1", row: 1, col: 0 })).toBe("after");
    expect(report_error).toHaveBeenCalledTimes(1);
    grid.destroy();
  });

  it("leaves everything to an app that prevents it", async () => {
    const { grid, store } = await mount_kept_grid();
    const restart = spyOn(store, "restart");
    grid.on("engine-failed", (event) => event.preventDefault());

    stop_through(grid);
    // The grid would have asked for this module first, and restarted then.
    await import("../src/engine-restart.js");

    expect(restart).not.toHaveBeenCalled();
    grid.destroy();
  });

  it("answers whoever asks before the cells are back", async () => {
    const { grid, store } = await mount_kept_grid();
    const asked = Promise.withResolvers<void>();
    const addr = { sheet: "s1", row: 1, col: 0 };
    // As the toolbar does, in the middle of the stop.
    grid.on("command-state-change", () => void grid.getFocusCellStyle());
    grid.on("engine-failed", () => {
      expect(store.getCellLoadState(addr)).toBe("unloaded");
      expect(store.queryCapability("s1").status).toBe("incomplete");
      expect(parseCellEntry("12.5").value).toEqual({ kind: "literal", value: 12.5 });
      expect(formulaTokens("=A1+1").length).toBeGreaterThan(0);
      expect_engine_failed(caught(() => store.exportSnapshot()));
      expect_engine_failed(caught(() => store.applyTransaction({ patches: [set_text("no")] })));
      asked.resolve();
    });
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => undefined);

    const notice = notice_with(grid, "had to restart");
    stop_through(grid);
    await asked.promise;
    await notice;

    expect(report_error).not.toHaveBeenCalled();
    expect(store.queryCapability("s1").status).toBe("complete");
    grid.destroy();
  });

  it("leaves the snapshot of a store without a grid as it was", async () => {
    const { grid } = await mount_kept_grid();
    const other = new SheetwriteStore(grid.store.getWorkbook());
    other.applyTransaction({ patches: [set_text("unsaved")] });
    const before = other.exportSnapshot();

    const notice = notice_with(grid, "had to restart");
    stop_through(grid);
    expect(other.exportSnapshot()).toEqual(before);

    await notice;
    other.dispose();
    grid.destroy();
  });

  it("restarts although every listener throws, and the app hears of it", async () => {
    const { grid } = await mount_kept_grid();
    const mistake = new Error("the app's own");
    const throws = () => {
      throw mistake;
    };
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => undefined);
    const notice = notice_with(grid, "had to restart");
    const listening = [
      grid.on("engine-failed", throws),
      grid.on("engine-restarted", throws),
      grid.on("command-state-change", throws),
      grid.on("selection", throws),
    ];

    expect_engine_failed(stop_through(grid));
    await notice;

    for (const stop_listening of listening) stop_listening();
    expect(report_error).toHaveBeenCalledWith(mistake);
    expect(grid.applyTransaction({ patches: [set_text("after")] }).status).toBe("applied");
    expect(text_at(grid, 0)).toBe("after");
    grid.destroy();
  });

  it("stores an open text in its own cell after clicks on another cell and sheet", async () => {
    const { grid } = await mount_kept_grid();
    grid.addSheet({ id: "s2", name: "Other" });
    grid.setActiveSheet("s1");
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 0 } });
    grid.beginEdit(2, 0, "mine");
    const elsewhere = { sheet: "s1", row: 4, col: 1 };
    const value_there = grid.store.getCell(elsewhere).resolved;
    grid.on("engine-failed", () => {
      grid.setSelection({ kind: "cell", addr: elsewhere });
      grid.setActiveSheet("s2");
    });

    const notice = notice_with(grid, "had to restart");
    stop_through(grid.store);
    await notice;
    document
      .querySelector("textarea.sheetwrite-editor")!
      .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));

    expect(text_at(grid, 2)).toBe("mine");
    expect(grid.store.getCell(elsewhere).resolved).toBe(value_there);
    grid.destroy();
  });

  it("goes on when an app's own code runs out of stack", async () => {
    const { grid, store } = await mount_kept_grid();
    const endless = (depth: number): number => endless(depth + 1) + 1;
    const stop_listening = store.on("change", () => endless(0));

    expect(() => store.applyTransaction({ patches: [set_text("typed")] })).toThrow(RangeError);
    stop_listening();

    expect(isSheetwriteReady()).toBe(true);
    expect(text_at(grid, 0)).toBe("typed");
    grid.destroy();
  });

  it("keeps every change when the engine stops while it calculates", async () => {
    const { grid, store } = await mount_kept_grid();
    grid.applyTransaction({ patches: [set_text("typed")] });
    spyOn(StoreDataEngine.prototype, "recomputeVolatile").mockImplementationOnce(trap);

    const notice = notice_with(grid, "had to restart");
    expect_engine_failed(caught(() => store.recalculateVolatile()));

    expect(await notice).toContain("If your last change is missing, make it again");
    expect(text_at(grid, 0)).toBe("typed");
    grid.destroy();
  });

  it("restarts once, not again and again, when it stops at a picture", async () => {
    const { grid, store } = await mount_kept_grid();
    grid.applyTransaction({ patches: [set_text("typed")] });
    const restart = spyOn(store, "restart");
    spyOn(SheetwriteStore.prototype, "getVisibleWindow").mockImplementation(trap);

    const notice = notice_with(grid, "can't go on");
    grid.refresh();
    await notice;

    expect(restart).toHaveBeenCalledTimes(1);
    expect(store.changesSinceKept.map(({ patches }) => patches)).toEqual([[set_text("typed")]]);
    grid.destroy();
  });

  it("says so when the workbook can't be made again", async () => {
    const { grid } = await mount_kept_grid();
    spyOn(StoreDataEngine.prototype, "restoreCells").mockImplementation(trap);
    const report_error = spyOn(globalThis, "reportError").mockImplementation(() => {});

    const notice = notice_with(grid, "can't go on");
    stop_through(grid);

    await notice;
    expect(report_error).toHaveBeenCalledTimes(1);
    grid.destroy();
  });
});

describe("engine failure", () => {
  it("stops the engine on a trap and makes every grid on it read-only", async () => {
    const first = mount_grid();
    const second = mount_grid();
    const first_events: Array<GridEvents["engine-failed"]> = [];
    const second_events: Array<GridEvents["engine-failed"]> = [];
    const command_states: Array<GridEvents["command-state-change"]> = [];
    first.on("engine-failed", (event) => first_events.push(event));
    second.on("engine-failed", (event) => second_events.push(event));
    first.on("command-state-change", (event) => command_states.push(event));

    const error = expect_engine_failed(stop_through(first));
    expect(error.cause).toBeInstanceOf(WebAssembly.RuntimeError);

    // Edits are refused at once; the event follows one microtask later.
    expect(first.applyTransaction({ patches: [set_text("refused")] })).toMatchObject({
      status: "noop",
      reason: "read-only",
    });
    await Promise.resolve();

    expect(first_events).toHaveLength(1);
    expect(first_events[0]?.error).toBe(error);
    expect(second_events).toHaveLength(1);
    // Command state reports read-only without reading the stuck store.
    expect(command_states.length).toBeGreaterThan(0);
    expect(second.applyTransaction({ patches: [set_text("refused")] })).toMatchObject({
      status: "noop",
      reason: "read-only",
    });

    // The host cannot switch editing back on while the engine is stopped.
    first.setReadOnly(false);
    expect(first.applyTransaction({ patches: [set_text("refused")] })).toMatchObject({
      status: "noop",
      reason: "read-only",
    });

    // Painting and selection no longer reach the stuck store.
    first.refresh();
    first.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 2, col: 2 } },
    });
    await Promise.resolve();

    expect(() => first.destroy()).not.toThrow();
    expect(() => second.destroy()).not.toThrow();
    expect(first_events).toHaveLength(1);
  });

  it("refuses work on stores of a stopped engine, and makes new ones at once", () => {
    const stopped = new SheetwriteStore(makeWorkbook(5), makeColumnarData(5));
    const snapshot = stopped.exportSnapshot();

    expect_engine_failed(stop_through(stopped));
    expect_engine_failed(caught(() => stopped.applyTransaction({ patches: [set_text("again")] })));
    expect_engine_failed(caught(() => stopped.recalculateVolatile()));
    expect_engine_failed(caught(() => stopped.loadPage("s1", { start: 0, columns: [], rows: [] })));
    // Disposal does not call the stuck cell store, so it cannot throw.
    expect(() => stopped.dispose()).not.toThrow();

    expect(isSheetwriteReady()).toBe(true);
    buildGrid(mountHost(), { workbook: makeWorkbook(5) }).destroy();
    const restarted = SheetwriteStore.fromSnapshot(snapshot);
    expect(restarted.applyTransaction({ patches: [set_text("kept")] }).status).toBe("applied");
    expect(restarted.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("kept");
    restarted.dispose();
  });

  it("stops the engine when it traps while an XLSX file is written", async () => {
    const file = await XlsxFile.open(false, { partBytes: 1_000, fileBytes: 1_000 });
    const { prototype } = getEngine().XlsxExport;
    const start_sheet = spyOn(prototype, "startPlainSheet").mockImplementation(trap);
    // After a real trap the file stays borrowed.
    const free = spyOn(prototype, "free").mockImplementation(() => {
      throw new Error("attempted to take ownership of Rust value while it was borrowed");
    });
    try {
      expect_engine_failed(caught(() => file.writePlainSheet([]).next()));
      expect(() => file.dispose()).not.toThrow();
    } finally {
      start_sheet.mockRestore();
      free.mockRestore();
    }
  });

  it("stops the engine when the first paint traps", async () => {
    const visible_window = spyOn(SheetwriteStore.prototype, "getVisibleWindow").mockImplementation(
      trap,
    );
    let grid: GridImpl;
    try {
      grid = mount_grid();
    } finally {
      visible_window.mockRestore();
    }

    const events: Array<GridEvents["engine-failed"]> = [];
    grid.on("engine-failed", (event) => events.push(event));
    await Promise.resolve();

    expect(events).toHaveLength(1);
    expect_engine_failed(events[0]?.error);
    expect(grid.applyTransaction({ patches: [set_text("refused")] })).toMatchObject({
      status: "noop",
      reason: "read-only",
    });
    grid.destroy();
  });

  it("keeps a restarted engine running when a grid uses a store from the stopped one", async () => {
    const bystander = new SheetwriteStore(makeWorkbook(5), makeColumnarData(5));
    const stopped = new SheetwriteStore(makeWorkbook(5), makeColumnarData(5));
    expect_engine_failed(stop_through(stopped));
    await initSheetwrite();
    const healthy = mount_grid();

    // Every frame read traps while the stale grid mounts; none may stop the running engine.
    const visible_window = spyOn(SheetwriteStore.prototype, "getVisibleWindow").mockImplementation(
      trap,
    );
    let stale: GridImpl;
    try {
      stale = mount_grid(bystander);
      stale.refresh();
    } finally {
      visible_window.mockRestore();
    }

    const events: Array<GridEvents["engine-failed"]> = [];
    stale.on("engine-failed", (event) => events.push(event));
    await Promise.resolve();

    expect(events).toHaveLength(1);
    expect(isSheetwriteReady()).toBe(true);
    expect(stale.applyTransaction({ patches: [set_text("refused")] })).toMatchObject({
      status: "noop",
      reason: "read-only",
    });
    expect(healthy.applyTransaction({ patches: [set_text("kept")] }).status).toBe("applied");
    // The stopped engine's store is out of the live set, so release does not read it.
    await releaseEngineMemory();
    expect(healthy.store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("kept");
    stopped.dispose();

    stale.destroy();
    healthy.destroy();
  });

  it("keeps the resource-limit error when a snapshot load traps", async () => {
    const snapshot = new SheetwriteStore(makeWorkbook(5), makeColumnarData(5)).exportSnapshot();
    spyOn(StoreDataEngine.prototype, "hydrateSnapshot").mockImplementation(trap_and_poison);
    const failure = caught(() => SheetwriteStore.fromSnapshot(snapshot));
    mock.restore();

    expect(failure).toMatchObject({
      name: "SnapshotValidationError",
      errors: [expect.objectContaining({ code: "resource-limit" })],
    });
    // The stuck store is not migrated, so memory release still works.
    await expect(releaseEngineMemory()).resolves.toMatchObject({
      wasmBytesBefore: expect.any(Number),
    });
  });

  it("stops the engine on a trap during memory release and types an allocation failure", async () => {
    const store = new SheetwriteStore(makeWorkbook(5), makeColumnarData(5));
    const prepare = spyOn(StoreDataEngine.prototype, "prepareMemoryRelease");

    // History migration wraps the allocation failure in its own error.
    prepare.mockImplementation(() => {
      throw new Error("Sheetwrite: compact history migration failed", {
        cause: new RangeError("Array buffer allocation failed"),
      });
    });
    await expect(releaseEngineMemory()).rejects.toMatchObject({
      code: "resource-limit",
      operation: "engine",
    });
    expect(isSheetwriteReady()).toBe(true);
    expect(store.applyTransaction({ patches: [set_text("kept")] }).status).toBe("applied");

    prepare.mockImplementation(trap);
    expect_engine_failed(await releaseEngineMemory().catch((error: unknown) => error));
    expect_engine_failed(caught(() => store.applyTransaction({ patches: [set_text("lost")] })));
  });
});
