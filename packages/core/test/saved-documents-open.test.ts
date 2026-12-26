// Whatever `exportSnapshot` gives, `fromSnapshot` opens with the default options. A limit that holds
// on opening but not while editing would lose the document.

import { afterAll, afterEach, beforeAll, describe, expect, it, type Mock, spyOn } from "bun:test";

import { getEngine } from "../src/engine.js";
import { SheetwriteError } from "../src/errors.js";
import { GridImpl } from "../src/grid.js";
import { initSheetwrite } from "../src/index.js";
import { gridFromSnapshot } from "../src/persistence.js";
import {
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  type SnapshotResourceLimits,
} from "../src/snapshot-limits.js";
import { SheetwriteStore } from "../src/store.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type {
  CellValue,
  DocumentOp,
  Problem,
  SheetSnapshot,
  Workbook,
  WorkbookSnapshot,
} from "../src/types.js";

let restore_stubs: () => void;
beforeAll(async () => {
  restore_stubs = installCanvasTestStubs();
  await initSheetwrite();
});
afterAll(() => restore_stubs());

const stores: SheetwriteStore[] = [];
afterEach(() => {
  for (const store of stores.splice(0)) store.dispose();
});

function track(store: SheetwriteStore): SheetwriteStore {
  stores.push(store);
  return store;
}

const { maxSheets: SHEETS, maxMetadataEntries: ENTRIES } = DEFAULT_SNAPSHOT_RESOURCE_LIMITS;
const ROWS = 1_048_576;

function workbook(): Workbook {
  const columns = [{ key: "a", header: "A", width: 80 }];
  return { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }] };
}

function edited(patches: DocumentOp[]): SheetwriteStore {
  // Many small edits would do the same, but slowly.
  const options = { transactionResourceLimits: { maxEncodedBytes: 100_000_000 } };
  const store = track(new SheetwriteStore(workbook(), undefined, options));
  expect(store.applyTransaction({ patches }).status).toBe("applied");
  return store;
}

/** So many cells with one text of 32,000 characters, each of them six bytes of JSON. */
function long_texts(cells: number): SheetwriteStore {
  const text = "\u0001".repeat(32_000);
  const column = Array.from({ length: cells }, () => text);
  return track(new SheetwriteStore(workbook(), { rowCount: cells, columns: { a: column } }));
}

describe("a saved document opens again", () => {
  const added_sheet_of = (row_count: number, index = 0): SheetSnapshot => ({
    id: `more-${index}`,
    name: `More ${index}`,
    order: index + 1,
    rowCount: row_count,
    columns: [{ key: "a", header: "A", width: 80 }],
    cells: [],
  });

  it.each<[string, () => SheetwriteStore]>([
    [
      "with more sheets than the default limit",
      () =>
        edited(
          Array.from({ length: SHEETS }, (_, index) => ({
            op: "addSheet",
            sheet: added_sheet_of(1, index),
          })),
        ),
    ],
    [
      "with more row heights and other entries than the default limit",
      () => {
        expect(ROWS).toBeGreaterThan(ENTRIES);
        const heights = Array.from({ length: ROWS }, (_, row): [number, { height: number }] => [
          row,
          { height: 30 },
        ]);
        return edited([{ op: "addSheet", sheet: { ...added_sheet_of(ROWS), rowMeta: heights } }]);
      },
    ],
    ["with more than 512 MiB of JSON", () => long_texts(2_800)],
  ])(
    "%s",
    (_what, make) => {
      const saved = make().exportSnapshot();
      const again = track(SheetwriteStore.fromSnapshot(saved));
      expect(again.getWorkbook().sheets).toHaveLength(saved.sheets.length);
    },
    30_000,
  );

  it.each<[keyof SnapshotResourceLimits, number]>([
    ["maxSheets", 0],
    ["maxSerializedBytes", 100],
    ["maxFilledCells", 1],
  ])("unless the app sets %s itself", (limit, value) => {
    const saved = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
      { op: "set", addr: { sheet: "s", row: 1, col: 0 }, value: { kind: "literal", value: 2 } },
    ]).exportSnapshot();
    const options = { snapshotResourceLimits: { [limit]: value } };
    expect(() => SheetwriteStore.fromSnapshot(saved, options)).toThrow(SheetwriteError);
  });

  it("unless the app set a limit for the workbook that it replaces", () => {
    const saved = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
      { op: "set", addr: { sheet: "s", row: 1, col: 0 }, value: { kind: "literal", value: 2 } },
    ]).exportSnapshot();
    const options = { snapshotResourceLimits: { maxFilledCells: 1 } };
    const store = track(new SheetwriteStore(workbook(), undefined, options));
    expect(() => store.replaceSnapshot(saved)).toThrow(SheetwriteError);
  });
});

describe("a workbook with more filled cells than edits may reach", () => {
  it("is announced on the console and to the listeners of its grid", async () => {
    const warn = spyOn(console, "warn").mockImplementation(() => {});
    const store = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
    ]);
    storeEngine(store)?.loadProblems.openedAboveLimit(1, 0);
    const host = document.createElement("div");
    document.body.append(host);
    const grid = new GridImpl(host, { workbook: store.getWorkbook() }, store);
    const problems: Problem[] = [];
    grid.on("data-problem", (problem) => problems.push(problem));

    await Promise.resolve();

    expect(problems.map(({ code }) => code)).toEqual(["above-cell-limit"]);
    expect(grid.getLoadProblems()).toEqual(problems);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s", row: 0, col: 0 },
          value: { kind: "literal", value: null },
        },
      ],
    });
    expect(grid.getLoadProblems()).toEqual([]);
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
    grid.destroy();
    host.remove();
  });
});

describe("the memory for a saved document", () => {
  const MIB = 1024 * 1024;
  const WIDTH = 20;
  const NO_ROOM = expect.objectContaining({ code: "resource-limit" });

  /** A document with a cell in `filled` rows, `step` rows apart, of each of its columns. */
  function columns_of(filled: number, step: number, value: CellValue): WorkbookSnapshot {
    const cells = Array.from({ length: filled * WIDTH }, (_, index) => ({
      rowOffset: Math.floor(index / WIDTH) * step,
      colOffset: index % WIDTH,
      value,
    }));
    const columns = Array.from({ length: WIDTH }, (_, column) => ({
      key: `c${column}`,
      header: "",
      width: 80,
    }));
    const block = { startRow: 0, startCol: 0, rowCount: ROWS, colCount: WIDTH, cells };
    return {
      schemaVersion: 2,
      workbook: { activeSheet: "s" },
      sheets: [{ id: "s", name: "S", order: 0, rowCount: ROWS, columns, cells: [block] }],
    };
  }

  /** Runs `work` as if the engine had only so many mebibytes left. */
  function with_memory_left(mebibytes: number, work: () => void): void {
    const buffer = { byteLength: 2 ** 32 - mebibytes * MIB } as ArrayBuffer;
    const memory = spyOn(getEngine(), "getMemory").mockReturnValue({
      buffer,
    } as WebAssembly.Memory);
    const room = spyOn(getEngine(), "hasRoomFor").mockReturnValue(false);
    try {
      work();
    } finally {
      room.mockRestore();
      memory.mockRestore();
    }
  }

  // What each takes was measured: 275 MiB, because cells far apart take room for whole pages, and
  // 25 MiB for formulas.
  it.each<[string, WorkbookSnapshot, number, number]>([
    ["cells far apart", columns_of(256, 4_096, { kind: "literal", value: 1 }), 200, 400],
    ["short formulas", columns_of(2_500, 1, { kind: "formula", src: "=1+1" }), 10, 60],
  ])("decides whether one with %s opens", (_what, saved, too_little, enough) => {
    const other = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
    ]);

    with_memory_left(too_little, () => {
      expect(() => gridFromSnapshot(document.createElement("div"), saved)).toThrow(NO_ROOM);
    });
    with_memory_left(enough, () => track(SheetwriteStore.fromSnapshot(saved)));

    expect(other.getCell({ sheet: "s", row: 0, col: 0 }).resolved).toBe(1);
  });

  it("refuses one that is too large even for an engine of its own", () => {
    const saved = columns_of(1, 1, { kind: "literal", value: 1 });
    const { Instance } = WebAssembly;
    const start = spyOn(WebAssembly, "Instance") as unknown as Mock<
      (module: WebAssembly.Module, imports: WebAssembly.Imports) => WebAssembly.Instance
    >;
    start.mockImplementation((module, imports) => {
      const { exports } = new Instance(module, imports);
      const cellstore_setSparseBlock = () => {
        throw new WebAssembly.RuntimeError("unreachable");
      };
      return { exports: { ...exports, cellstore_setSparseBlock } };
    });
    try {
      with_memory_left(100, () => {
        expect(() => SheetwriteStore.fromSnapshot(saved)).toThrow(NO_ROOM);
      });
    } finally {
      start.mockRestore();
    }
  });
});
