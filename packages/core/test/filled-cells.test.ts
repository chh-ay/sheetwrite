import { afterEach, beforeAll, describe, expect, it, spyOn } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import {
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  SnapshotResourceError,
  WORKBOOK_SCHEMA_VERSION,
} from "../src/document-protocol.js";
import { getEngine } from "../src/engine.js";
import { initSheetwrite } from "../src/index.js";
import { SheetwriteStore } from "../src/store.js";
import { storeEngine } from "../src/store/engine-registry.js";
import type {
  CellValue,
  Column,
  DocumentOp,
  Range,
  SheetSnapshot,
  WorkbookSnapshot,
} from "../src/types.js";

const DATA = "s0";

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

function columns(count: number): Column[] {
  return Array.from({ length: count }, (_, index) => ({
    key: `c${index}`,
    header: `C${index}`,
    width: 80,
    type: "number" as const,
  }));
}

const number = (value: number): CellValue => ({ kind: "literal", value });
const EMPTY: CellValue = { kind: "literal", value: null };

/** A sheet of this size with 7 in its last cell. */
function almost_empty_sheet(index: number, rows: number, width: number): SheetSnapshot {
  return {
    id: `s${index}`,
    name: `Sheet ${index}`,
    order: index,
    rowCount: rows,
    columns: columns(width),
    cells: [
      {
        startRow: 0,
        startCol: 0,
        rowCount: rows,
        colCount: width,
        cells: [{ rowOffset: rows - 1, colOffset: width - 1, value: number(7) }],
      },
    ],
  };
}

function snapshot(count: number, rows: number, width: number): WorkbookSnapshot {
  return {
    schemaVersion: WORKBOOK_SCHEMA_VERSION,
    workbook: { activeSheet: DATA },
    sheets: Array.from({ length: count }, (_, index) => almost_empty_sheet(index, rows, width)),
  };
}

const area = (row: number, rows: number, width: number): Range => ({
  sheet: DATA,
  start: { row, col: 0 },
  end: { row: row + rows - 1, col: width - 1 },
});

/** Fills whole rows with their row number. */
function fill_rows(row: number, rows: number, width: number): DocumentOp {
  const values = Array.from(
    { length: rows * width },
    (_, index) => row + Math.floor(index / width),
  );
  return {
    op: "setBlock",
    range: area(row, rows, width),
    block: { rowCount: rows, colCount: width, values },
  };
}

const write = (row: number, value: CellValue): DocumentOp => ({
  op: "set",
  addr: { sheet: DATA, row, col: 0 },
  value,
});

function controller_of(store: SheetwriteStore): DocumentController {
  return new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => {
      throw new Error(`Rejected: ${JSON.stringify(issues)}`);
    },
    onHistoryApplied: () => {},
  });
}

describe("large sheets with few filled cells", () => {
  /** Rows and columns; such a sheet starts in pages and moves to dense cells once a quarter is filled. */
  const LARGE = [20_000, 5] as const;

  it.each([7, 50, 200])("%d of them open, and keep their cells", (count) => {
    const saved = snapshot(count, 200_000, 16);
    const store = track(SheetwriteStore.fromSnapshot(saved));

    const last = { sheet: `s${count - 1}`, row: 199_999, col: 15 };
    expect(store.getCell(last).resolved).toBe(7);
    expect(store.exportSnapshot().sheets).toEqual(saved.sheets);
  });

  it("are read like any other sheet, however large", () => {
    const [rows, width] = [1_000_000, 30];
    const store = track(SheetwriteStore.fromSnapshot(snapshot(1, rows, width)));

    expect(store.isPaged(DATA)).toBe(false);
    expect(store.queryCapability(DATA)).toEqual({ status: "complete" });
    expect(store.getCellLoadState({ sheet: DATA, row: 2, col: 2 })).toBe("loaded-empty");
    expect(store.isRangeFullyLoaded(area(0, rows, width))).toBe(true);
    const window = store.getVisibleWindow(DATA, { start: rows - 2, end: rows }, [28, 29]);
    expect(Array.from(window.values)).toEqual([null, null, null, 7]);
  });

  it("can be filled later, and that is undone and redone as one edit", () => {
    const store = track(SheetwriteStore.fromSnapshot(snapshot(1, ...LARGE)));
    const controller = controller_of(store);
    const before = store.exportSnapshot().sheets;

    expect(controller.commit([fill_rows(0, 6_000, 5)], "api").status).toBe("applied");
    const filled = store.exportSnapshot().sheets;
    expect(store.getCell({ sheet: DATA, row: 5_999, col: 4 }).resolved).toBe(5_999);

    controller.undo();
    expect(store.exportSnapshot().sheets).toEqual(before);
    controller.redo();
    expect(store.exportSnapshot().sheets).toEqual(filled);
    controller.destroy();
  });

  it("end the same for two people who fill one together, in other steps", () => {
    const start = snapshot(1, ...LARGE);
    const [first, second] = [0, 1].map(() => track(SheetwriteStore.fromSnapshot(start)));
    if (!first || !second) throw new Error("expected two stores");
    const mine = [0, 1, 2].map((step) => fill_rows(step * 1_000, 1_000, 5));
    const theirs = [fill_rows(10_000, 3_000, 5), write(0, { kind: "formula", src: "=SUM(B:B)" })];

    // One gets the edits one by one, the other all at once.
    for (const operation of [...mine, ...theirs]) {
      expect(first.applyTransaction({ patches: [operation] }).status).toBe("applied");
    }
    const all = { patches: [...mine, ...theirs] };
    expect(second.applyTransaction(all, { source: "remote" }).status).toBe("applied");

    expect(second.exportSnapshot().sheets).toEqual(first.exportSnapshot().sheets);
    const total = { sheet: DATA, row: 0, col: 0 };
    expect(second.getCell(total).resolved).toBe(first.getCell(total).resolved);
  });
});

describe("the limit on filled cells", () => {
  /** Ten rows of one column: five filled cells, which is the limit. */
  function full_store(): SheetwriteStore {
    const store = new SheetwriteStore(
      {
        activeSheet: DATA,
        sheets: [{ id: DATA, name: "Data", rowCount: 10, columns: columns(1) }],
      },
      undefined,
      { snapshotResourceLimits: { maxFilledCells: 5 } },
    );
    expect(store.applyTransaction({ patches: [fill_rows(0, 5, 1)] }).status).toBe("applied");
    return track(store);
  }

  it("refuses the edit that would pass it, says how many cells fit, and changes nothing", () => {
    const store = full_store();
    const before = store.exportSnapshot().sheets;

    const refused = store.applyTransaction({ patches: [write(4, number(1)), write(5, number(1))] });

    expect(refused).toMatchObject({
      status: "rejected",
      issues: [{ kind: "resource-limit", resource: "filled-cells", actual: 6, max: 5 }],
    });
    if (refused.status !== "rejected") throw new Error("expected a rejected transaction");
    expect(refused.issues[0]?.message).toContain("would have 6 filled cells, and at most 5 fit");
    expect(store.exportSnapshot().sheets).toEqual(before);
  });

  const bold = { bold: true };
  it.each<[string, DocumentOp[]]>([
    ["overwrites a cell", [write(0, number(9))]],
    [
      "writes a range again, with formats",
      [fill_rows(0, 5, 1), { op: "setRangeStyle", range: area(0, 5, 1), style: bold }],
    ],
    [
      "replaces a range by fewer cells",
      [
        {
          op: "setRange",
          range: area(0, 5, 1),
          cells: [{ rowOffset: 1, colOffset: 0, value: number(1) }],
        },
      ],
    ],
    [
      "writes a block that is empty below the filled cells",
      [
        {
          op: "setBlock",
          range: area(0, 10, 1),
          block: { rowCount: 10, colCount: 1, values: [1, 2, 3, 4, 5, ...Array(5).fill(null)] },
        },
      ],
    ],
    ["empties a cell", [write(0, number(1)), { op: "clearRange", range: area(0, 1, 1) }]],
    [
      "merges filled and empty cells",
      [
        {
          op: "setRange",
          range: area(3, 3, 1),
          cells: [number(4), EMPTY, EMPTY].map((value, row) => ({
            rowOffset: row,
            colOffset: 0,
            value,
          })),
        },
        { op: "addMerge", sheet: DATA, merge: { r0: 3, c0: 0, r1: 5, c1: 0 } },
      ],
    ],
    [
      "clears cells and fills as many others",
      [{ op: "clearRange", range: area(0, 2, 1) }, fill_rows(7, 2, 1)],
    ],
    [
      "formats a written range piece by piece",
      [
        fill_rows(0, 5, 1),
        { op: "setRangeStyle", range: area(0, 3, 1), style: bold },
        { op: "setRangeStyle", range: area(3, 2, 1), style: bold },
      ],
    ],
  ])("allows an edit that %s", (_what, patches) => {
    expect(full_store().applyTransaction({ patches }).status).toBe("applied");
  });

  it.each<[string, DocumentOp[]]>([
    [
      "writes below rows that it removes",
      [
        { op: "removeRows", sheet: DATA, at: 0, count: 1 },
        write(4, number(1)),
        write(5, number(1)),
      ],
    ],
    [
      "fills one more cell than it clears",
      [{ op: "clearRange", range: area(0, 2, 1) }, fill_rows(6, 3, 1)],
    ],
    ["formats one more cell", [{ op: "setRangeStyle", range: area(0, 6, 1), style: bold }]],
  ])("refuses an edit that %s, and takes it back", (_what, patches) => {
    const store = full_store();
    const before = store.exportSnapshot().sheets;

    expect(store.applyTransaction({ patches })).toMatchObject({
      status: "rejected",
      issues: [{ resource: "filled-cells", actual: 6, max: 5 }],
    });
    expect(store.exportSnapshot().sheets).toEqual(before);
  });

  it("doesn't count all cells again for each typed one", () => {
    // Its 100 places are more than the limit, so only a count tells how many are filled.
    const sheet = { id: DATA, name: "Data", rowCount: 100, columns: columns(1) };
    const limits = { snapshotResourceLimits: { maxFilledCells: 20 } };
    const store = track(
      new SheetwriteStore({ activeSheet: DATA, sheets: [sheet] }, undefined, limits),
    );
    const count = spyOn(getEngine().CellStore.prototype, "storedCells");

    for (let row = 0; row < 15; row += 1) {
      expect(store.applyTransaction({ patches: [write(row, number(1))] }).status).toBe("applied");
    }

    expect(count).toHaveBeenCalledTimes(1);
    count.mockRestore();
  });

  it("refuses to format a whole sheet without trying it", () => {
    const sheet = { id: DATA, name: "Data", rowCount: 1_000_000, columns: columns(1_000) };
    const store = track(new SheetwriteStore({ activeSheet: DATA, sheets: [sheet] }));
    const engine = storeEngine(store);
    if (!engine) throw new Error("expected an engine");
    const apply = spyOn(engine, "applyPatches");

    const whole: DocumentOp = {
      op: "setRangeStyle",
      range: area(0, 1_000_000, 1_000),
      style: bold,
    };
    expect(store.applyTransaction({ patches: [whole] })).toMatchObject({
      status: "rejected",
      issues: [{ resource: "filled-cells", actual: 1_000_000_000 }],
    });
    expect(apply).not.toHaveBeenCalled();
  });

  it("never refuses what someone else did, and lets a person make room afterwards", () => {
    const store = full_store();
    const theirs = { patches: [fill_rows(5, 2, 1)] };
    expect(store.applyTransaction(theirs, { source: "remote" }).status).toBe("applied");

    expect(store.applyTransaction({ patches: [write(8, number(1))] }).status).toBe("rejected");
    for (const row of [0, 1, 2]) {
      expect(store.applyTransaction({ patches: [write(row, EMPTY)] }).status).toBe("applied");
    }
    expect(store.applyTransaction({ patches: [write(8, number(1))] }).status).toBe("applied");
  });

  it("never refuses an undo", () => {
    const store = full_store();
    const controller = controller_of(store);
    const clear: DocumentOp = { op: "clearRange", range: area(0, 5, 1) };
    expect(controller.commit([clear], "api").status).toBe("applied");
    controller.applyRemoteOperations([fill_rows(5, 5, 1)]);

    controller.undo();

    expect(store.getCell({ sheet: DATA, row: 4, col: 0 }).resolved).toBe(4);
    controller.destroy();
  });

  it("is checked when a workbook opens, and a host can only lower it", () => {
    const { maxFilledCells: most } = DEFAULT_SNAPSHOT_RESOURCE_LIMITS;
    const open = (rows: number, max: number) =>
      new SheetwriteStore(
        {
          activeSheet: DATA,
          sheets: [{ id: DATA, name: "Data", rowCount: 10, columns: columns(1) }],
        },
        { rowCount: rows, columns: { c0: Array.from({ length: rows }, () => 1) } },
        { snapshotResourceLimits: { maxFilledCells: max } },
      );

    track(open(5, 5));
    expect(() => open(6, 5)).toThrow(SnapshotResourceError);

    const store = track(open(5, most * 2));
    expect(store.exportSnapshot().sheets[0]?.cells[0]?.cells).toHaveLength(5);
  });
});
