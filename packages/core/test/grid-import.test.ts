import { afterEach, beforeAll, beforeEach, describe, expect, it, spyOn } from "bun:test";

import { expectDifferent, expectSame } from "../../../test/expect-same.js";
import { openCsv } from "../src/csv/read-csv.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { MemoryPersistenceAdapter } from "../src/persistence.js";
import { SheetwriteStore } from "../src/store.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { SyncCoordinator } from "../src/sync.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid, WorkbookSnapshot } from "../src/types.js";
import { setXlsxWorkbookBackend } from "../src/xlsx-slots.js";
import { elementAdded, keepXlsxSlots, makeColumnarData, makeWorkbook } from "./fixtures.js";

const IMPORTED_SHEET: WorkbookSnapshot["sheets"][number] = {
  id: "new",
  name: "Imported",
  order: 0,
  rowCount: 1,
  columns: [{ key: "value", header: "Value", width: 100 }],
  cells: [
    {
      startRow: 0,
      startCol: 0,
      rowCount: 1,
      colCount: 1,
      cells: [{ rowOffset: 0, colOffset: 0, value: { kind: "literal", value: 42 } }],
    },
  ],
};

const IMPORTED: WorkbookSnapshot = {
  schemaVersion: 1,
  workbook: { activeSheet: "new" },
  sheets: [IMPORTED_SHEET],
};

let grid: Grid;
let host: HTMLDivElement;
let restore: () => void;
let restore_xlsx_slots: () => void;

beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore_xlsx_slots = keepXlsxSlots();
  restore = installCanvasTestStubs();
  host = document.createElement("div");
  document.body.append(host);
  grid = buildGrid(host, { workbook: makeWorkbook(), data: makeColumnarData() });
});
afterEach(() => {
  grid.destroy();
  host.remove();
  restore();
  restore_xlsx_slots();
});

it.each([
  ["new", ["new"], "new"],
  ["s1", ["s1"], "s1"],
  // A hidden active sheet hands over to its nearest visible neighbour.
  ["hidden", ["left", "hidden", "right"], "right"],
] as const)(
  "replaces the document on sheet %s in the same grid and clears history",
  async (active, ids, expected) => {
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: "edited" },
        },
      ],
    });
    expect(grid.getCommandState("undo").disabled).toBe(false);
    const viewport = host.querySelector(".sheetwrite-viewport");
    await grid.importWorkbook({
      ...IMPORTED,
      workbook: { activeSheet: active },
      sheets: ids.map((id, order) => ({
        ...IMPORTED_SHEET,
        id,
        name: id,
        order,
        ...(id === "hidden" && { visibility: "hidden" as const }),
      })),
    });

    expect(grid.getActiveSheet()).toBe(expected);
    expect(grid.store.getCell({ sheet: expected, row: 0, col: 0 }).resolved).toBe(42);
    expect(grid.exportSnapshot().sheets.map((sheet) => sheet.id)).toEqual([...ids]);
    expect(grid.getCellInput(1, 0)).toBeNull();
    expectSame(host.querySelector(".sheetwrite-viewport"), viewport);
    expect(grid.getCommandState("undo").disabled).toBe(true);
    expect(grid.getCommandState("redo").disabled).toBe(true);
  },
);

it("keeps the old document and history when parsing or validation fails", async () => {
  grid.applyTransaction({
    patches: [
      {
        op: "set",
        addr: { sheet: "s1", row: 0, col: 0 },
        value: { kind: "literal", value: "edited" },
      },
    ],
  });
  const before = grid.exportSnapshot();
  await expect(
    grid.importWorkbook(async () => {
      throw new Error("broken ZIP");
    }),
  ).rejects.toThrow("broken ZIP");
  await expect(grid.importWorkbook({ ...IMPORTED, sheets: [] })).rejects.toMatchObject({
    code: "invalid-snapshot",
  });
  expect(grid.exportSnapshot()).toEqual(before);
  expect(grid.getCommandState("undo").disabled).toBe(false);
});

it("releases the old engine storage after replacement", async () => {
  const old = storeEngine(grid.store);
  if (!old) throw new Error("Expected owned engine");
  expect(
    old.getRuntimeResourceSnapshot("teardown", "before").wasm.logicalLiveBytes,
  ).toBeGreaterThan(0);

  await grid.importWorkbook(IMPORTED);
  expectDifferent(storeEngine(grid.store), old);
  const released = old.getRuntimeResourceSnapshot("teardown", "after-destroy");
  expect(released.wasm.logicalLiveBytes).toBe(0);
  expect(released.jsOwners).toEqual([]);
});

describe("importing a filled store", () => {
  const filled_store = (): SheetwriteStore => SheetwriteStore.fromSnapshot(IMPORTED);
  const is_freed = (store: SheetwriteStore): boolean => storeEngine(store)?.isDisposed ?? true;

  it("shows its workbook, which the old owner can no longer free or change", async () => {
    const filled = filled_store();
    const old = storeEngine(grid.store);

    await grid.importWorkbook(async () => filled);
    filled.dispose();

    expect(grid.getActiveSheet()).toBe("new");
    expect(grid.store.getCell({ sheet: "new", row: 0, col: 0 }).resolved).toBe(42);
    expect(old?.isDisposed).toBe(true);
    expect(is_freed(filled)).toBe(true);
    expect(filled.getWorkbook().sheets.map((sheet) => sheet.id)).toEqual(["s1"]);

    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "new", row: 0, col: 0 },
          value: { kind: "literal", value: 43 },
        },
      ],
    });
    grid.actions.undo();
    expect(grid.store.getCell({ sheet: "new", row: 0, col: 0 }).resolved).toBe(42);
  });

  it("frees a store that arrives after the import was cancelled", async () => {
    const started = Promise.withResolvers<void>();
    const loaded = Promise.withResolvers<SheetwriteStore>();
    const controller = new AbortController();
    const before = grid.exportSnapshot();
    const load = () => {
      started.resolve();
      return loaded.promise;
    };
    const pending = grid
      .importWorkbook(load, { signal: controller.signal })
      .catch((error: unknown) => error);
    await started.promise;
    controller.abort();
    await pending;

    const late = filled_store();
    loaded.resolve(late);
    await loaded.promise;
    await Promise.resolve();

    expect(is_freed(late)).toBe(true);
    expect(grid.exportSnapshot()).toEqual(before);
  });

  it("frees a store it refuses, but never the one it shows", async () => {
    const sync = new SyncCoordinator(grid, new MemoryPersistenceAdapter(), {
      documentId: "sync-doc",
      serverVersion: 0,
      initialConnection: "online",
    });
    const refused = filled_store();
    await expect(grid.importWorkbook(refused)).rejects.toMatchObject({ code: "unavailable" });
    expect(is_freed(refused)).toBe(true);
    sync.destroy();

    // Freed already, and the grid's own.
    for (const store of [refused, grid.store]) {
      await expect(grid.importWorkbook(store)).rejects.toMatchObject({
        code: "unavailable",
        operation: "workbook-import",
      });
    }
    expect(storeEngine(grid.store)?.isDisposed).toBe(false);
  });

  it("opens a CSV file", async () => {
    await grid.importWorkbook(async (signal) => {
      const opened = await openCsv("name,amount\nPen,1.5\n", { signal, sheetName: "Prices" });
      return opened.workbook;
    });

    const [sheet] = grid.store.getWorkbook().sheets;
    expect(sheet?.name).toBe("Prices");
    expect(grid.store.getCell({ sheet: grid.getActiveSheet(), row: 1, col: 1 }).resolved).toBe(1.5);
  });
});

it.each(["online", "offline"] as const)(
  "blocks replacement while a %s collaboration session is attached",
  async (initial_connection) => {
    const before = grid.exportSnapshot();
    const sync = new SyncCoordinator(grid, new MemoryPersistenceAdapter(), {
      documentId: "sync-doc",
      serverVersion: 0,
      initialConnection: initial_connection,
    });
    await expect(grid.importWorkbook(IMPORTED)).rejects.toMatchObject({ code: "unavailable" });
    expect(grid.exportSnapshot()).toEqual(before);
    sync.destroy();
    await grid.importWorkbook(IMPORTED);
    expect(grid.getActiveSheet()).toBe("new");
  },
);

it.each(["host signal", "destroy", "a newer import"])(
  "aborts a pending loader on %s",
  async (cause) => {
    const started = Promise.withResolvers<AbortSignal>();
    const loaded = Promise.withResolvers<WorkbookSnapshot>();
    const controller = new AbortController();
    const before = grid.exportSnapshot();
    const pending = grid.importWorkbook(
      (signal) => {
        started.resolve(signal);
        return loaded.promise;
      },
      { signal: controller.signal },
    );
    const rejected = pending.catch((error: unknown) => error);
    const signal = await started.promise;
    if (cause === "destroy") grid.destroy();
    else if (cause === "a newer import") await grid.importWorkbook(IMPORTED);
    else controller.abort();
    expect(signal.aborted).toBe(true);
    // The import rejects before its loader settles.
    expect(await rejected).toBe(signal.reason);
    loaded.resolve({ ...IMPORTED, workbook: { activeSheet: "s1" } });
    if (cause === "host signal") expect(grid.exportSnapshot()).toEqual(before);
    // A newer import wins over the late result of the aborted one.
    if (cause === "a newer import") expect(grid.getActiveSheet()).toBe("new");
  },
);

it("stops an old-document summary before it can read the replacement", async () => {
  const rows = 100_000;
  grid.destroy();
  grid = buildGrid(host, { workbook: makeWorkbook(rows), data: makeColumnarData(rows) });
  grid.setSelection({
    kind: "range",
    range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: rows - 1, col: 2 } },
  });
  const read = Promise.withResolvers<void>();
  const get_window = grid.store.getVisibleWindow.bind(grid.store);
  const observe = spyOn(grid.store, "getVisibleWindow").mockImplementation((...args) => {
    const window = get_window(...args);
    read.resolve();
    return window;
  });
  const summary = grid.summarizeSelection().catch((error: unknown) => error);
  await read.promise;
  await grid.importWorkbook(IMPORTED);
  const outcome: unknown = await summary;
  expect(outcome).toMatchObject({ name: "AbortError" });
  expect(grid.store.getCell({ sheet: "new", row: 0, col: 0 }).resolved).toBe(42);
  observe.mockRestore();
});

it("offers the accessible XLSX command only with a backend, and asks before the chosen file replaces the workbook", async () => {
  grid.setConfig({ ribbon: true });
  await elementAdded(host, ".sheetwrite-ribbon", HTMLDivElement);
  const file_tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find(
    (tab) => tab.textContent === "File",
  );
  if (!file_tab) throw new Error("Expected File tab");
  file_tab.click();
  // Core reads CSV files itself.
  const shown = (label: string) => host.querySelector(`[aria-label="${label}"]:not([hidden])`);
  expect(shown("Import CSV")).not.toBeNull();
  expect(shown("Import XLSX")).toBeNull();

  setXlsxWorkbookBackend({
    name: "picker-test",
    fromXlsxWorkbook: async () => IMPORTED,
    toXlsxWorkbook: async () => new Uint8Array(),
  });
  grid.setConfig({ ribbon: { mode: "compact" } });
  // The ribbon opens on Home; File's panel is built when the tab is chosen.
  await elementAdded(host, '.sheetwrite-ribbon[data-mode="compact"]', HTMLDivElement);
  const next_file_tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find(
    (tab) => tab.textContent === "File",
  );
  if (!next_file_tab) throw new Error("Expected File tab");
  expect(next_file_tab.hidden).toBe(false);
  next_file_tab.click();
  const command = host.querySelector('[aria-label="Import XLSX"]');
  if (!(command instanceof HTMLButtonElement)) throw new Error("Expected import button");
  expect(command.disabled).toBe(false);
  const picker_added = elementAdded(host, 'input[type="file"]', HTMLInputElement);
  command.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  const picker = await picker_added;
  expect(picker.getAttribute("aria-label")).toBe("Import XLSX");
  const imported = Promise.withResolvers<void>();
  const stop = grid.on("active-sheet", () => imported.resolve());
  Object.defineProperty(picker, "files", {
    value: { item: () => new File(["xlsx"], "book.xlsx") },
  });
  const question_added = elementAdded(host, "dialog", HTMLDialogElement);
  picker.dispatchEvent(new Event("change"));
  const question = await question_added;
  expect(grid.getActiveSheet()).toBe("s1");
  question.querySelector<HTMLButtonElement>(".sheetwrite-dialog-default")?.click();
  await imported.promise;
  stop();
  expect(grid.store.getCell({ sheet: "new", row: 0, col: 0 }).resolved).toBe(42);
});
