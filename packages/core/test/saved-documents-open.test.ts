// Whatever `exportSnapshot` gives, `fromSnapshot` opens with the default options. A limit that holds
// on opening but not while editing would lose the document.

import { afterEach, beforeAll, describe, expect, it, spyOn } from "bun:test";

import {
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  type SnapshotResourceLimits,
} from "../src/document-protocol.js";
import { getEngine } from "../src/engine.js";
import { GridImpl } from "../src/grid.js";
import { createGridFromSnapshot, initSheetwrite } from "../src/index.js";
import { SheetwriteStore } from "../src/store.js";
import { assertRoomForSnapshot, reportOpenedAboveLimit } from "../src/store/opening.js";
import type { DocumentOp, Problem, Workbook, WorkbookSnapshot } from "../src/types.js";

beforeAll(async () => {
  await initSheetwrite();
});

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
  const store = track(new SheetwriteStore(workbook()));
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
      "with more row groups, notes and other entries than the default limit",
      () => {
        const row_groups = Array.from({ length: ENTRIES / 2 + 1 }, (_, row) => ({
          start: row,
          end: row,
          collapsed: false,
        }));
        const second = added_sheet(0);
        return edited([
          second,
          { op: "setSheetMeta", sheet: "s", patch: { rowGroups: row_groups } },
          {
            op: "setSheetMeta",
            sheet: "s",
            patch: { filters: [[0, { kind: "contains", text: "x" }]] },
          },
        ]);
      },
    ],
    ["with more than 512 MiB of JSON", () => long_texts(17_000)],
  ])("%s", (_what, make) => {
    const saved = make().exportSnapshot();
    const again = track(SheetwriteStore.fromSnapshot(saved));
    expect(again.getWorkbook().sheets).toHaveLength(saved.sheets.length);
  });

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
    expect(() => SheetwriteStore.fromSnapshot(saved, options)).toThrow(limit);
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
    const { asked, fake } = engine(4 * GIB - 1_000, 10);
    expect(() => assertRoomForSnapshot(fake, snapshot(200_000))).toThrow(
      "needs more memory than is left",
    );
    assertRoomForSnapshot(fake, snapshot(1_000));
    expect(asked).toHaveLength(2);
  });

  it("is checked before a grid opens it, and the other workbooks go on", () => {
    const other = edited([
      { op: "set", addr: { sheet: "s", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
    ]);
    const saved = long_texts(9_000).exportSnapshot();
    const room = spyOn(getEngine(), "hasRoomFor").mockReturnValue(false);

    const host = document.createElement("div");
    expect(() => createGridFromSnapshot(host, saved)).toThrow("needs more memory than is left");

    room.mockRestore();
    expect(other.getCell({ sheet: "s", row: 0, col: 0 }).resolved).toBe(1);
  });
});
