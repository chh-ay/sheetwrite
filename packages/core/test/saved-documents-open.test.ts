// Whatever `exportSnapshot` gives, `fromSnapshot` opens with the default options. A limit that holds
// on opening but not while editing would lose the document.

import { afterAll, afterEach, beforeAll, describe, expect, it, spyOn } from "bun:test";

import {
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  type SnapshotResourceLimits,
} from "../src/document-protocol.js";
import { getEngine } from "../src/engine.js";
import { GridImpl } from "../src/grid.js";
import { createGridFromSnapshot, initSheetwrite } from "../src/index.js";
import { SheetwriteStore } from "../src/store.js";
import { assertRoomForSnapshot, reportOpenedAboveLimit } from "../src/store/opening.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, Problem, Workbook, WorkbookSnapshot } from "../src/types.js";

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
  const columns = [{ key: "a", header: "A", width: 80, type: "text" as const }];
  return { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }] };
}

function edited(patches: DocumentOp[]): SheetwriteStore {
  // Many small edits would do the same, but slowly.
  const transactionResourceLimits = { maxEncodedBytes: 100_000_000 };
  const store = track(new SheetwriteStore(workbook(), undefined, { transactionResourceLimits }));
  expect(store.applyTransaction({ patches }).status).toBe("applied");
  return store;
}

/** So many cells with one text of 32,000 characters: much JSON, but little memory. */
function long_texts(cells: number): SheetwriteStore {
  const text = "x".repeat(32_000);
  const column = Array.from({ length: cells }, () => text);
  return track(new SheetwriteStore(workbook(), { rowCount: cells, columns: { a: column } }));
}

describe("a saved document opens again", () => {
  const added_sheet = (index: number): DocumentOp => ({
    op: "addSheet",
    sheet: {
      id: `more-${index}`,
      name: `More ${index}`,
      order: index + 1,
      rowCount: 1,
      columns: [{ key: "a", header: "A", width: 80, type: "text" }],
      cells: [],
    },
  });

  it.each<[string, () => SheetwriteStore]>([
    [
      "with more sheets than the default limit",
      () => edited(Array.from({ length: SHEETS }, (_, index) => added_sheet(index))),
    ],
    [
      "with more row groups and other entries than the default limit",
      () => {
        const row_groups = Array.from({ length: ENTRIES + 1 }, (_, row) => ({
          start: row,
          end: row,
          collapsed: false,
        }));
        return edited([{ op: "setSheetMeta", sheet: "s", patch: { rowGroups: row_groups } }]);
      },
    ],
    ["with more than 512 MiB of JSON", () => long_texts(17_000)],
  ])("%s", (_what, make) => {
    const saved = make().exportSnapshot();
    const again = track(SheetwriteStore.fromSnapshot(saved));
    expect(again.getWorkbook().sheets).toHaveLength(saved.sheets.length);
  });

  it.each<[keyof SnapshotResourceLimits, number, string]>([
    ["maxSheets", 0, "maxSheets"],
    ["maxSerializedBytes", 100, "maxSerializedBytes"],
    ["maxFilledCells", 1, "would have 2 filled cells"],
  ])("unless the app sets %s itself", (limit, value, message) => {
    const saved = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
      { op: "set", addr: { sheet: "s", row: 1, col: 0 }, value: { kind: "literal", value: 2 } },
    ]).exportSnapshot();
    const options = { snapshotResourceLimits: { [limit]: value } };
    expect(() => SheetwriteStore.fromSnapshot(saved, options)).toThrow(message);
  });
});

describe("a workbook with more filled cells than edits may reach", () => {
  it("is announced on the console and to the listeners of its grid", async () => {
    const warn = spyOn(console, "warn").mockImplementation(() => {});
    const store = new SheetwriteStore(workbook());
    reportOpenedAboveLimit(store, 26_000_000, 25_000_000);
    const host = document.createElement("div");
    document.body.append(host);
    const grid = new GridImpl(host, { workbook: store.getWorkbook() }, store);
    const problems: Problem[] = [];
    grid.on("data-problem", (problem) => problems.push(problem));

    await Promise.resolve();

    expect(problems.map(({ code }) => code)).toEqual(["above-cell-limit"]);
    expect(problems[0]?.message).toContain("26,000,000 filled cells");
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
    grid.destroy();
    host.remove();
    store.dispose();
  });
});

describe("the memory for a saved document", () => {
  const GIB = 1024 ** 3;
  /** An engine whose memory has this size, and room for `room` mebibytes more. */
  function engine(bytes: number, room: number) {
    const asked: number[] = [];
    const fake = {
      getMemory: () => ({ buffer: { byteLength: bytes } }),
      hasRoomFor: (mebibytes: number) => {
        asked.push(mebibytes);
        return mebibytes <= room;
      },
    };
    return { asked, fake: fake as unknown as Parameters<typeof assertRoomForSnapshot>[0] };
  }

  function snapshot(cells: number): WorkbookSnapshot {
    const cell = { rowOffset: 0, colOffset: 0, value: { kind: "literal" as const, value: 1 } };
    const block = { startRow: 0, startCol: 0, rowCount: ROWS, colCount: 1 };
    const [sheet] = workbook().sheets;
    if (!sheet) throw new Error("expected a sheet");
    return {
      schemaVersion: 1,
      workbook: { activeSheet: "s" },
      sheets: [
        {
          id: sheet.id,
          name: sheet.name,
          order: 0,
          rowCount: ROWS,
          columns: sheet.columns,
          cells: [{ ...block, cells: Array.from({ length: cells }, () => cell) }],
        },
      ],
    } as WorkbookSnapshot;
  }

  it("isn't asked for when the document is small", () => {
    const { asked, fake } = engine(GIB, 0);
    assertRoomForSnapshot(fake, snapshot(1_000));
    expect(asked).toEqual([]);
  });

  it("is checked near the end of the engine's memory, and a document without room is refused", () => {
    const { asked, fake } = engine(4 * GIB, 10);
    expect(() => assertRoomForSnapshot(fake, snapshot(200_000))).toThrow(
      "needs more memory than is left",
    );
    assertRoomForSnapshot(fake, snapshot(1_000));
    expect(asked).toHaveLength(2);
  });

  it("counts equal texts once", () => {
    const { asked, fake } = engine(4 * GIB - 100 * 1024 * 1024, 0);
    assertRoomForSnapshot(fake, long_texts(2_000).exportSnapshot());
    expect(asked).toEqual([]);
  });

  it("is checked before a grid opens it, and the other workbooks go on", () => {
    const other = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
    ]);
    const saved = other.exportSnapshot();
    const memory = spyOn(getEngine(), "getMemory").mockReturnValue(engine(4 * GIB, 0).fake.getMemory());
    const room = spyOn(getEngine(), "hasRoomFor").mockReturnValue(false);

    const host = document.createElement("div");
    expect(() => createGridFromSnapshot(host, saved)).toThrow("needs more memory than is left");

    room.mockRestore();
    memory.mockRestore();
    expect(other.getCell({ sheet: "s", row: 0, col: 0 }).resolved).toBe(1);
  });
});
