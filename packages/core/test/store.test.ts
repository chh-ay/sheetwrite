import { beforeAll, describe, expect, it } from "bun:test";

import {
  resolveTransactionResourceLimits,
  validateTransactionResources,
  validateWorkbookSnapshot,
} from "../src/document-protocol.js";
import { releaseEngineMemory } from "../src/engine-memory.js";
import { initSheetwrite } from "../src/grid.js";
import { encodeRestoreBlock } from "../src/restore-block.js";
import { IncompleteDataError, SheetwriteStore } from "../src/store.js";
import type {
  CellAddress,
  CellScalar,
  CellStyle,
  ChangeEvent,
  CommitReason,
  DocumentOp,
  ProtectionResolver,
  Workbook,
} from "../src/types.js";
import { makeColumnarData, makeWorkbook } from "./fixtures.js";

const addr = (row: number, col: number) => ({ sheet: "s1", row, col });
const at = (sheet: string, row: number, col: number) => ({ sheet, row, col });
const set_literal = (
  address: CellAddress,
  value: string | number | boolean | null,
  style?: CellStyle,
): DocumentOp => ({
  op: "set",
  addr: address,
  value: { kind: "literal", value },
  ...(style && { style }),
});
const set_formula = (address: CellAddress, src: string, style?: CellStyle): DocumentOp => ({
  op: "set",
  addr: address,
  value: { kind: "formula", src },
  ...(style && { style }),
});
const set_ref = (address: CellAddress, target: CellAddress, style?: CellStyle): DocumentOp => ({
  op: "set",
  addr: address,
  value: { kind: "ref", target },
  ...(style && { style }),
});
const paged_store = (rows: number, options: Record<string, number> = {}) =>
  new SheetwriteStore(makeWorkbook(rows), undefined, { storage: "paged", ...options });
function with_second_sheet(rows: number): Workbook {
  const workbook = makeWorkbook(rows);
  workbook.sheets.push({ ...structuredClone(workbook.sheets[0]!), id: "s2", name: "Second" });
  return workbook;
}

const ALL_SOURCE_COLUMN_BANDS = [{ start: 0, end: 3, keys: ["name", "amount", "city"] }] as const;
const NAME_SOURCE_COLUMN_BAND = [{ start: 0, end: 1, keys: ["name"] }] as const;

beforeAll(async () => {
  await initSheetwrite();
});

describe("SheetwriteStore", () => {
  it("returns transaction outcomes from synchronous view and row mutators", () => {
    const store = new SheetwriteStore(makeWorkbook(4), makeColumnarData(4));
    try {
      const mutations = [
        () => store.setViewSort("s1", [{ col: 1, ascending: false }]),
        () => store.setViewSort("s1", [{ col: 1, ascending: true }]),
        () => store.setColumnFilter("s1", 0, { kind: "contains", text: "Customer" }),
        () => store.filterBy("s1", 0, "Customer 0"),
        () => store.hideRows("s1", [0]),
        () => store.showRows("s1", [0]),
        () => store.groupRows("s1", 1, 2),
        () => store.setGroupCollapsed("s1", 1, true),
        () => store.ungroupRows("s1", 1, 2),
        () => store.clearView("s1"),
      ];
      for (const mutate of mutations) expect(mutate()).toMatchObject({ status: "applied" });
      expect(store.clearView("s1")).toMatchObject({ status: "noop", reason: "empty" });
      expect(store.setColumnFilter("s1", 0, null)).toMatchObject({
        status: "noop",
        reason: "empty",
      });
      expect(store.hideRows("s1", [-1])).toMatchObject({ status: "noop" });
    } finally {
      store.dispose();
    }

    const bounded = new SheetwriteStore(makeWorkbook(4), undefined, {
      transactionResourceLimits: { maxOperations: 0 },
    });
    try {
      expect(bounded.setViewSort("s1", [{ col: 0, ascending: true }])).toMatchObject({
        status: "rejected",
      });
      expect(bounded.hideRows("s1", [0])).toMatchObject({ status: "rejected" });
      expect(bounded.getWorkbook().sheets[0]?.sortKeys ?? []).toEqual([]);
      expect(bounded.hiddenRows("s1")).toEqual([]);
    } finally {
      bounded.dispose();
    }
  });

  it("restores captured history as a JSON-safe operation after committed string collection", () => {
    const store = new SheetwriteStore(makeWorkbook(3));
    const range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } };
    try {
      store.applyTransaction({
        patches: [
          set_literal(addr(0, 0), "original"),
          set_formula(addr(1, 0), '=A1&"!"', { underline: true }),
        ],
      });
      const before = store.getVisibleWindow("s1", { start: 0, end: 1 }, [0]);
      const issuing_epoch = before.stringPoolEpoch;
      expect(before.values[0]).toBe("original");
      const history = store.captureRangeHistory(range);
      if (!history) throw new Error("Expected captured text history");
      try {
        let observed_sweep = false;
        for (let edit = 0; edit < 6_000; edit++) {
          store.applyTransaction({
            patches: [
              {
                op: "set",
                addr: addr(0, 0),
                value: { kind: "literal", value: `${edit}-${"x".repeat(128)}` },
              },
            ],
          });
          const refreshed = store.getVisibleWindow("s1", { start: 0, end: 1 }, [0]);
          if (refreshed.stringPoolEpoch !== issuing_epoch) {
            expect(refreshed.stringPoolIds?.[0]).toBe(before.stringPoolIds?.[0]);
            expect(refreshed.values[0]).toBe(`${edit}-${"x".repeat(128)}`);
            observed_sweep = true;
            break;
          }
        }
        expect(observed_sweep).toBe(true);
        const restore = history.toDocumentOp(range);
        expect(JSON.parse(JSON.stringify(restore))).toEqual(restore);
        store.applyTransaction({ patches: [{ op: "clearRange", range }] });
        store.applyTransaction({ patches: [restore] });
        expect(store.getVisibleWindow("s1", { start: 0, end: 1 }, [0]).values[0]).toBe("original");
        expect(store.getFormula(addr(1, 0))).toBe('=A1&"!"');
        expect(store.getCell(addr(1, 0))).toMatchObject({
          resolved: "original!",
          style: { underline: true },
        });
      } finally {
        history.dispose();
      }
    } finally {
      store.dispose();
    }
  });

  it("loads formula CellValues from columnar data through the calc engine", async () => {
    const workbook = makeWorkbook(3);
    const store = new SheetwriteStore(workbook, {
      rowCount: 3,
      columns: {
        name: ["a", "b", "c"],
        amount: [10, { kind: "formula", src: "=B1*2" }, { kind: "formula", src: "=SUM(B1:B2)" }],
      },
    });

    expect(store.getCell(addr(1, 1)).resolved).toBe(20);
    expect(store.getCell(addr(2, 1)).resolved).toBe(30);
    expect(store.getFormula(addr(1, 1))).toBe("=B1*2");

    store.dispose();
  });

  it("keeps ref shadows live in windows, queries, and formulas", () => {
    const store = new SheetwriteStore(makeWorkbook(5));
    store.applyTransaction({
      patches: [
        set_literal(addr(0, 0), 41),
        set_ref(addr(1, 0), addr(0, 0)),
        set_formula(addr(2, 0), "=A2+1"),
      ],
    });

    // The window reads the ref's displayed value without a JS overlay, so the raw
    // typed-array fields stay attached (worker zero-copy path).
    const view = store.getVisibleWindow("s1", { start: 0, end: 3 }, [0]);
    expect(view.values[1]).toBe(41);
    expect(view.valueKinds).toBeDefined();

    expect(store.getCell(addr(2, 0)).resolved).toBe(42);

    // Editing the target refreshes the displayed reference value and dependents.
    store.applyTransaction({
      patches: [set_literal(addr(0, 0), 10)],
    });
    expect(store.getVisibleWindow("s1", { start: 1, end: 2 }, [0]).values[0]).toBe(10);
    expect(store.getCell(addr(2, 0)).resolved).toBe(11);
  });

  it("keeps local change payloads bounded to their own transaction", () => {
    const store = new SheetwriteStore(makeWorkbook(5));
    store.applyTransaction({
      patches: [set_literal(addr(0, 0), 0)],
    });
    const events: ChangeEvent[] = [];
    store.on("change", (event) => events.push(event));

    for (let index = 0; index < 128; index++) {
      store.applyTransaction({
        patches: [set_literal(addr(0, 0), index % 2)],
      });
    }

    expect(events).toHaveLength(128);
    expect(events.every((event) => event.transaction.patches.length === 1)).toBe(true);
    expect(events[0]?.transaction.patches[0]).toMatchObject({
      op: "set",
      value: { kind: "literal", value: 0 },
    });
    expect(events[1]?.transaction.patches[0]).toMatchObject({
      op: "set",
      value: { kind: "literal", value: 1 },
    });
    expect(
      new Set(events.map(({ epoch: _epoch, ...event }) => JSON.stringify(event).length)).size,
    ).toBe(1);
    expect(events.every((event) => !("dirty" in event))).toBe(true);
    store.dispose();
  });

  for (const operation of ["setBlock", "setRange", "clearRange"] as const) {
    it(`preserves resolved before-values and styles in ${operation} rollback events`, () => {
      const store = new SheetwriteStore(makeWorkbook(3));
      const initial_values = ["雪😀", true, null, 7, null, null] as const;
      const bold_style = { bold: true };
      store.applyTransaction({
        patches: [
          {
            op: "setBlock",
            range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 2 } },
            block: {
              rowCount: 2,
              colCount: 3,
              values: [...initial_values],
              styleTable: [bold_style],
              styleIds: [0, 0, 0, 0, 0, 0],
              formulas: [
                [2, "=1/0"],
                [4, "=A2*2"],
              ],
              refs: [[5, addr(0, 0)]],
            },
          },
        ],
      });
      store.setDetailedChangeCapture(true);
      const events: ChangeEvent[] = [];
      store.on("change", (event) => events.push(event));
      const range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 2 } };
      const replacement: DocumentOp =
        operation === "setBlock"
          ? {
              op: "setBlock",
              range,
              block: { rowCount: 2, colCount: 3, values: [null, null, null, null, null, null] },
            }
          : operation === "clearRange"
            ? { op: "clearRange", range, style: false }
            : {
                op: "setRange",
                range,
                cells: Array.from({ length: initial_values.length }, (_, offset) => ({
                  rowOffset: Math.floor(offset / 3),
                  colOffset: offset % 3,
                  value: { kind: "literal" as const, value: null },
                })),
              };
      expect(store.applyTransaction({ patches: [replacement] }).status).toBe("applied");
      expect(
        events.map((event) =>
          event.changes.map((change) => ({
            addr: change.addr,
            oldValue: change.oldValue,
            newValue: change.newValue,
            oldStyle: change.oldStyle,
          })),
        ),
      ).toEqual([
        ["雪😀", true, "#DIV/0!", 7, 14, "雪😀"].map((value, offset) => ({
          addr: addr(Math.floor(offset / 3), offset % 3),
          oldValue: { kind: "literal", value },
          newValue: { kind: "literal", value: null },
          oldStyle: bold_style,
        })),
      ]);
      store.dispose();
    });
  }

  it("captures resolved spill children before clearing their complete spill", () => {
    const store = new SheetwriteStore(makeWorkbook(2));
    store.applyTransaction({
      patches: [set_formula(addr(0, 0), "=SEQUENCE(2,2)")],
    });
    store.setDetailedChangeCapture(true);
    const events: ChangeEvent[] = [];
    store.on("change", (event) => events.push(event));

    expect(
      store.applyTransaction({
        patches: [
          {
            op: "clearRange",
            range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
            style: false,
          },
        ],
      }).status,
    ).toBe("applied");
    expect(events.flatMap((event) => event.changes.map((change) => change.oldValue))).toEqual(
      [1, 2, 3, 4].map((value) => ({ kind: "literal", value })),
    );
    expect(store.getFormula(addr(0, 0))).toBeNull();
    expect(store.getCell(addr(1, 1)).resolved).toBeNull();
    store.dispose();
  });

  it("keeps rewritten formula source authoritative across row and column deletes", () => {
    const row_store = new SheetwriteStore(makeWorkbook(8));
    row_store.applyTransaction({
      patches: [
        set_literal(addr(0, 0), 1),
        set_literal(addr(1, 0), 2),
        set_literal(addr(2, 0), 3),
        set_literal(addr(3, 0), 4),
        set_formula(addr(5, 1), "=$A$2"),
        set_formula(addr(6, 1), "=SUM(A1:A4)"),
      ],
    });
    row_store.applyTransaction({
      patches: [{ op: "removeRows", sheet: "s1", at: 1, count: 2 }],
    });

    expect(row_store.getCell(addr(3, 1)).resolved).toBe("#REF!");
    expect(row_store.getFormula(addr(3, 1))).toBe("=#REF!");
    expect(row_store.getCell(addr(4, 1)).resolved).toBe(5);
    expect(row_store.getFormula(addr(4, 1))).toBe("=SUM(A1:A2)");

    const invalid_source = row_store.getFormula(addr(3, 1));
    expect(invalid_source).not.toBeNull();
    row_store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: addr(0, 2),
          value: { kind: "formula", src: invalid_source! },
        },
      ],
    });
    expect(row_store.getCell(addr(0, 2)).resolved).toBe("#REF!");

    const column_workbook: Workbook = {
      activeSheet: "s1",
      sheets: [
        {
          id: "s1",
          name: "Sheet 1",
          rowCount: 3,
          columns: Array.from({ length: 7 }, (_, index) => ({
            key: `c${index}`,
            header: `C${index}`,
            width: 80,
            type: "number" as const,
          })),
        },
      ],
    };
    const column_store = new SheetwriteStore(column_workbook);
    column_store.applyTransaction({
      patches: [
        set_literal(addr(0, 0), 1),
        set_literal(addr(0, 1), 2),
        set_literal(addr(0, 2), 3),
        set_literal(addr(0, 3), 4),
        set_formula(addr(1, 4), "=B1"),
        set_formula(addr(1, 5), "=SUM(A1:D1)"),
      ],
    });
    column_store.applyTransaction({
      patches: [{ op: "removeColumns", sheet: "s1", at: 1, count: 2 }],
    });

    expect(column_store.getCell(addr(1, 2)).resolved).toBe("#REF!");
    expect(column_store.getFormula(addr(1, 2))).toBe("=#REF!");
    expect(column_store.getCell(addr(1, 3)).resolved).toBe(5);
    expect(column_store.getFormula(addr(1, 3))).toBe("=SUM(A1:B1)");
  });

  it("rewrites cross-sheet formulas without shifting unrelated absolute targets", () => {
    const column = { key: "v", header: "V", width: 80, type: "number" as const };
    const workbook: Workbook = {
      activeSheet: "source",
      sheets: (
        [
          ["source", "Source Data"],
          ["other", "Other"],
          ["summary", "Summary"],
        ] as const
      ).map(([id, name]) => ({ id, name, rowCount: 5, columns: [column] })),
    };
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        set_literal(at("source", 1, 0), 9),
        set_literal(at("other", 0, 0), 7),
        set_formula(at("summary", 0, 0), "='Source Data'!$A$2"),
        set_formula(at("summary", 1, 0), "=Other!A1"),
      ],
    });
    store.applyTransaction({
      patches: [{ op: "addRows", sheet: "source", at: 1, count: 1 }],
    });

    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(9);
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("='Source Data'!$A$3");
    expect(store.getCell({ sheet: "summary", row: 1, col: 0 }).resolved).toBe(7);
    expect(store.getFormula({ sheet: "summary", row: 1, col: 0 })).toBe("=Other!A1");

    store.applyTransaction({
      patches: [{ op: "removeRows", sheet: "source", at: 2, count: 1 }],
    });
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe("#REF!");
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("=#REF!");
    expect(store.getCell({ sheet: "summary", row: 1, col: 0 }).resolved).toBe(7);
  });

  it("reads a range's values row by row across read chunks, and stops when the caller does", () => {
    const rows = 5_000;
    const store = new SheetwriteStore(makeWorkbook(rows), makeColumnarData(rows));
    // Corners in either order; 5,000 rows span two of the engine reads.
    const values = store
      .cellValues({ sheet: "s1", start: { row: rows - 1, col: 1 }, end: { row: 4_094, col: 0 } })
      .toArray();

    expect(values.length).toBe((rows - 4_094) * 2);
    expect(values.slice(0, 4)).toEqual([
      { row: 4_094, col: 0, value: "Customer 4094" },
      { row: 4_094, col: 1, value: 40_940.5 },
      { row: 4_095, col: 0, value: "Customer 4095" },
      { row: 4_095, col: 1, value: 40_950.5 },
    ]);
    expect(values.at(-1)).toEqual({ row: rows - 1, col: 1, value: (rows - 1) * 10 + 0.5 });
    expect(
      store
        .cellValues({ sheet: "s1", start: { row: 0, col: 1 }, end: { row: rows - 1, col: 1 } })
        .filter((cell) => (cell.value as number) > 100)
        .take(2)
        .map((cell) => cell.row)
        .toArray(),
    ).toEqual([10, 11]);
    store.dispose();
  });

  it("preserves boolean literals and formulas through windows, queries, and snapshots", () => {
    const store = new SheetwriteStore(makeWorkbook(6));
    store.applyTransaction({
      patches: [
        set_literal(addr(0, 0), false),
        set_literal(addr(1, 0), true),
        set_formula(addr(2, 0), "=1=1"),
        set_formula(addr(3, 0), "=1=2"),
        set_literal(addr(4, 0), 7),
      ],
    });

    expect(store.getCell(addr(0, 0)).resolved).toBe(false);
    expect(store.getCell(addr(2, 0)).resolved).toBe(true);
    expect(store.getVisibleWindow("s1", { start: 0, end: 6 }, [0]).values).toEqual([
      false,
      true,
      true,
      false,
      7,
      null,
    ]);
    expect(store.distinctValues("s1", 0)).toEqual([false, true, 7, null]);

    store.setColumnFilter("s1", 0, { kind: "values", values: [true] });
    expect(store.getVisibleWindow("s1", { start: 0, end: 2 }, [0]).values).toEqual([true, true]);
    store.setColumnFilter("s1", 0, null);
    store.setViewSort("s1", [{ col: 0, ascending: true }]);
    expect(store.getVisibleWindow("s1", { start: 0, end: 6 }, [0]).values).toEqual([
      7,
      false,
      false,
      true,
      true,
      null,
    ]);

    expect(
      store
        .exportSnapshot()
        .sheets[0]!.cells.flatMap((block) => block.cells)
        .find((cell) => cell.rowOffset === 0 && cell.colOffset === 0)?.value,
    ).toEqual({ kind: "literal", value: false });
    store.dispose();
  });

  it("keeps formula-name source authoritative across structural edits and snapshot reload", () => {
    const workbook = makeWorkbook(6);
    const store = new SheetwriteStore(workbook);
    try {
      expect(
        store.applyTransaction({
          patches: [
            set_literal(addr(1, 1), 7),
            { op: "setNamedRange", namedRange: { name: "Input", formula: "='Sheet 1'!$B$2*2" } },
            set_formula(addr(0, 2), "=Input"),
          ],
        }).status,
      ).toBe("applied");
      expect(store.getCell(addr(0, 2)).resolved).toBe(14);
      expect(
        store.applyTransaction({
          patches: [{ op: "moveRows", sheet: "s1", from: 1, count: 1, to: 3 }],
        }).status,
      ).toBe("applied");
      expect(store.getCell(addr(0, 2)).resolved).toBe(14);
      expect(store.exportSnapshot().workbook.namedRanges?.[0]?.formula).toContain("'Sheet 1'!$B$4");
      expect(
        store.applyTransaction({ patches: [{ op: "renameSheet", sheet: "s1", name: "New name" }] })
          .status,
      ).toBe("applied");
      const snapshot = store.exportSnapshot();
      expect(snapshot.workbook.namedRanges?.[0]?.formula).toContain("'New name'!$B$4");
      const restored = SheetwriteStore.fromSnapshot(snapshot);
      try {
        expect(restored.getCell(addr(0, 2)).resolved).toBe(14);
      } finally {
        restored.dispose();
      }
    } finally {
      store.dispose();
    }
  });

  // Excel stores a typed #N/A as an error value; text that reads #N/A stays text.
  it("keeps a typed error constant an error value through formulas, blocks and snapshots", () => {
    const store = new SheetwriteStore(makeWorkbook(4));
    try {
      expect(
        store.applyTransaction({
          patches: [
            { op: "set", addr: addr(0, 1), value: { kind: "error", error: "#N/A" } },
            set_literal(addr(1, 1), "#N/A"),
            {
              op: "setBlock",
              range: { sheet: "s1", start: { row: 2, col: 1 }, end: { row: 2, col: 1 } },
              block: { rowCount: 1, colCount: 1, values: ["#DIV/0!"], errors: [[0, "#DIV/0!"]] },
            },
            set_formula(addr(0, 2), "=ISNA(B1)"),
            set_formula(addr(1, 2), "=ISNA(B2)"),
            set_formula(addr(2, 2), "=ERROR.TYPE(B3)"),
          ],
        }).status,
      ).toBe("applied");
      expect(store.getCell(addr(0, 1))).toMatchObject({ resolved: "#N/A", error: "#N/A" });
      expect(store.getCell(addr(1, 1)).error).toBeUndefined();
      expect([0, 1, 2].map((row) => store.getCell(addr(row, 2)).resolved)).toEqual([
        true,
        false,
        2,
      ]);

      const snapshot = store.exportSnapshot();
      expect(validateWorkbookSnapshot(snapshot).ok).toBe(true);
      const restored = SheetwriteStore.fromSnapshot(JSON.parse(JSON.stringify(snapshot)));
      try {
        expect([0, 1, 2].map((row) => restored.getCell(addr(row, 1)).error)).toEqual([
          "#N/A",
          undefined,
          "#DIV/0!",
        ]);
      } finally {
        restored.dispose();
      }
    } finally {
      store.dispose();
    }
  });

  it("resolves scoped named ranges and recalculates volatile formulas from one instant", () => {
    const columns = Array.from({ length: 4 }, (_, col) => ({
      key: `c${col}`,
      header: `C${col}`,
      width: 80,
      type: "number" as const,
    }));
    const workbook: Workbook = {
      activeSheet: "summary",
      sheets: [
        { id: "data", name: "Data", rowCount: 4, columns },
        { id: "summary", name: "Summary", rowCount: 2, columns },
        { id: "other", name: "Other", rowCount: 1, columns },
      ],
    };
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        set_literal(at("data", 0, 0), 1),
        set_literal(at("data", 1, 0), 2),
        set_literal(at("data", 2, 0), 3),
        set_literal(at("data", 0, 1), 10),
        set_literal(at("data", 1, 1), 20),
        set_literal(at("data", 2, 1), 30),
        set_formula(at("summary", 0, 0), "=SUM(Values)"),
        set_formula(at("other", 0, 0), "=SUM(Values)"),
        {
          op: "setNamedRange",
          namedRange: {
            name: "Values",
            range: {
              sheet: "data",
              start: { row: 0, col: 0 },
              end: { row: 2, col: 0 },
            },
          },
        },
        {
          op: "setNamedRange",
          namedRange: {
            name: "Values",
            scope: "summary",
            range: {
              sheet: "data",
              start: { row: 0, col: 1 },
              end: { row: 2, col: 1 },
            },
          },
        },
        set_formula(at("summary", 0, 2), "=TODAY()"),
        set_formula(at("summary", 0, 3), "=NOW()"),
      ],
    });

    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(60);
    expect(store.getCell({ sheet: "other", row: 0, col: 0 }).resolved).toBe(6);
    let volatile_events = 0;
    store.on("change", (event) => {
      if (event.transaction.patches.length === 0) volatile_events += 1;
    });
    const now = new Date("2026-07-13T18:00:00.000Z");
    const serial = now.getTime() / 86_400_000 + 25_569;
    store.recalculateVolatile(now);
    expect(store.getCell({ sheet: "summary", row: 0, col: 2 }).resolved).toBe(Math.floor(serial));
    expect(store.getCell({ sheet: "summary", row: 0, col: 3 }).resolved).toBe(serial);
    expect(volatile_events).toBe(1);

    store.applyTransaction({
      patches: [{ op: "addRows", sheet: "data", at: 1, count: 1 }],
    });
    expect(store.getCell({ sheet: "other", row: 0, col: 0 }).resolved).toBe(6);
    expect(store.exportSnapshot().workbook.namedRanges).toEqual([
      {
        name: "Values",
        range: {
          sheet: "data",
          start: { row: 0, col: 0 },
          end: { row: 3, col: 0 },
        },
      },
      {
        name: "Values",
        scope: "summary",
        range: {
          sheet: "data",
          start: { row: 0, col: 1 },
          end: { row: 3, col: 1 },
        },
      },
    ]);
    const hydrated = SheetwriteStore.fromSnapshot(store.exportSnapshot());
    expect(hydrated.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(60);
    expect(hydrated.getCell({ sheet: "other", row: 0, col: 0 }).resolved).toBe(6);
    hydrated.dispose();
    store.applyTransaction({
      patches: [{ op: "moveRows", sheet: "data", from: 0, count: 4, to: 1 }],
    });
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(60);
    expect(store.getCell({ sheet: "other", row: 0, col: 0 }).resolved).toBe(6);
    expect(store.exportSnapshot().workbook.namedRanges?.map((range) => range.range)).toEqual([
      {
        sheet: "data",
        start: { row: 1, col: 0 },
        end: { row: 4, col: 0 },
      },
      {
        sheet: "data",
        start: { row: 1, col: 1 },
        end: { row: 4, col: 1 },
      },
    ]);
    store.applyTransaction({
      patches: [{ op: "moveColumns", sheet: "data", from: 0, count: 2, to: 2 }],
    });
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(60);
    expect(store.getCell({ sheet: "other", row: 0, col: 0 }).resolved).toBe(6);
    expect(store.exportSnapshot().workbook.namedRanges?.map((range) => range.range)).toEqual([
      {
        sheet: "data",
        start: { row: 1, col: 2 },
        end: { row: 4, col: 2 },
      },
      {
        sheet: "data",
        start: { row: 1, col: 3 },
        end: { row: 4, col: 3 },
      },
    ]);

    store.applyTransaction({
      patches: [{ op: "removeNamedRange", name: "Values", scope: "summary" }],
    });
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(6);
    store.dispose();
  });

  it("gives each cell of a packed block the style its table id names", () => {
    const store = new SheetwriteStore(makeWorkbook(3));
    const italic: CellStyle = { italic: true };
    const bold: CellStyle = { bold: true };
    const style_table = [italic, {}, bold, { bold: true }, { color: "#ff0000" }];
    const style_ids = [2, 0, 1, 3, 2, 0];
    const range = { sheet: "s1", start: addr(0, 0), end: addr(1, 2) };
    // A formula (offset 1) and a ref (offset 5) take their own table ids, not the first cell's.
    const block = {
      rowCount: 2,
      colCount: 3,
      values: [1, null, 3, 4, 5, null],
      formulas: [[1, "=A1*2"]] as [number, string][],
      refs: [[5, addr(0, 0)]] as [number, CellAddress][],
      styleTable: style_table,
      styleIds: style_ids,
    };
    expect(store.applyTransaction({ patches: [{ op: "setBlock", range, block }] }).status).toBe(
      "applied",
    );

    const shown = [0, 1, 2, 3, 4, 5].map(
      (offset) => store.getCell(addr(Math.floor(offset / 3), offset % 3)).style,
    );
    expect(shown).toEqual([bold, italic, {}, bold, bold, italic]);
    store.dispose();
  });

  it("writes consecutive cell sets with one engine write, each keeping its style, the later of two writes last", () => {
    const store = new SheetwriteStore(makeWorkbook(20));
    const bold = { bold: true };
    expect(store.applyTransaction({ patches: [set_literal(addr(5, 2), 0, bold)] }).status).toBe(
      "applied",
    );
    store.resetRangeMutationAllocationStats();

    const result = store.applyTransaction({
      patches: [
        set_literal(addr(0, 0), "first"),
        set_literal(addr(5, 2), 7),
        set_formula(addr(19, 1), "=C6*2"),
        // A second write to a cell starts a new engine write, so it lands last;
        // a cell past the sheet is skipped and ends that write.
        set_literal(addr(0, 0), "second"),
        set_literal(addr(25, 0), "past the last row"),
        set_literal(addr(1, 0), "after a refused cell"),
      ],
    });

    expect(result.status).toBe("applied");
    expect(store.getRangeMutationAllocationStats().ffiCalls).toBe(3);
    expect(store.getCell(addr(0, 0)).resolved).toBe("second");
    expect(store.getCell(addr(5, 2))).toMatchObject({ resolved: 7, style: bold });
    expect(store.getCell(addr(19, 1)).resolved).toBe(14);
    expect(store.getCell(addr(1, 0)).resolved).toBe("after a refused cell");
    store.dispose();
  });
});

describe("datasource row hydration", () => {
  it("keeps empty numeric cells and boolean text cells during page hydration", () => {
    const store = new SheetwriteStore(makeWorkbook(5));
    store.loadPage("s1", 0, ALL_SOURCE_COLUMN_BANDS, [{ name: true, amount: null, city: false }]);

    expect(store.getCell(addr(0, 0)).resolved).toBe(true);
    expect(store.getCell(addr(0, 1)).resolved).toBeNull();
    expect(store.getCell(addr(0, 2)).resolved).toBe(false);
    store.dispose();
  });
});

describe("stable formula sheet identity", () => {
  function lifecycle_workbook(): Workbook {
    return {
      activeSheet: "summary",
      sheets: [
        {
          id: "source",
          name: "Sales",
          rowCount: 2,
          columns: [{ key: "value", header: "Value", width: 100, type: "number" }],
        },
        {
          id: "summary",
          name: "Summary",
          rowCount: 2,
          columns: [
            { key: "result", header: "Result", width: 100, type: "number" },
            { key: "next", header: "Next", width: 100, type: "number" },
          ],
        },
      ],
    };
  }

  it("rewrites references through renameSheet, quoting names and saving the new name", () => {
    const workbook = lifecycle_workbook();
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        set_literal(at("source", 0, 0), 4),
        set_formula(at("summary", 0, 0), "=Sales!A1+1"),
      ],
    });

    const rename = (name: string) =>
      store.applyTransaction({ patches: [{ op: "renameSheet", sheet: "source", name }] }).status;

    expect(rename("Sales Data")).toBe("applied");
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("='Sales Data'!A1+1");
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(5);

    expect(rename("O'Brien")).toBe("applied");
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("='O''Brien'!A1+1");
    const round_trip = validateWorkbookSnapshot(JSON.parse(JSON.stringify(store.exportSnapshot())));
    expect(round_trip.ok).toBe(true);
    if (!round_trip.ok) throw new Error("renamed snapshot did not validate");
    const summary = round_trip.value.sheets.find((sheet) => sheet.id === "summary");
    expect(summary?.cells.flatMap((block) => block.cells).map((cell) => cell.value)).toContainEqual(
      {
        kind: "formula",
        src: "='O''Brien'!A1+1",
      },
    );

    expect(rename("Sales")).toBe("applied");
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("=Sales!A1+1");
    store.dispose();
  });

  it("turns references to a removed sheet into #REF! through their dependents", () => {
    const workbook = lifecycle_workbook();
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        set_literal(at("source", 0, 0), 4),
        set_formula(at("summary", 0, 0), "=Sales!A1+1"),
        set_formula(at("summary", 0, 1), "=A1+1"),
      ],
    });
    expect(store.getCell({ sheet: "summary", row: 0, col: 1 }).resolved).toBe(6);

    const remove_source = () =>
      store.applyTransaction({ patches: [{ op: "removeSheet", sheet: "source" }] });
    expect(remove_source().status).toBe("applied");

    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("=#REF!+1");
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe("#REF!");
    expect(store.getCell({ sheet: "summary", row: 0, col: 1 }).resolved).toBe("#REF!");
    expect(remove_source()).toMatchObject({
      status: "rejected",
      issues: [{ kind: "sheet-lifecycle", code: "sheet-not-found", sheet: "source" }],
    });
    store.dispose();
  });

  it("clears a cell reference into a removed sheet, as into a deleted row", async () => {
    const store = new SheetwriteStore(lifecycle_workbook());
    const cell = at("summary", 0, 0);
    store.applyTransaction({
      patches: [
        set_literal(at("source", 0, 0), 4),
        set_ref(cell, at("source", 0, 0), { bold: true }),
      ],
    });
    expect(store.getCell(cell).resolved).toBe(4);

    expect(
      store.applyTransaction({ patches: [{ op: "removeSheet", sheet: "source" }] }).status,
    ).toBe("applied");
    expect(store.getRefTarget(cell)).toBeNull();
    expect(store.getCell(cell)).toMatchObject({ resolved: null, style: { bold: true } });

    // The cell is an ordinary one again: a range edit can keep it for its
    // undo, and the engine's memory can be released.
    const history = store.captureRangeHistory({ sheet: "summary", start: cell, end: cell });
    expect(history).not.toBeNull();
    history?.dispose();
    await releaseEngineMemory();
    expect(store.getCell(cell).resolved).toBeNull();
    store.dispose();
  });
});

describe("range-native mutations", () => {
  it("stores every block string across text packing chunks, ASCII or not", () => {
    // More strings than one packing chunk (65,536), with non-ASCII text only
    // in the second chunk and an empty string on each side of the boundary.
    const rows = 70_000;
    const text_at = (row: number): string => {
      if (row === 65_535 || row === 65_536) return "";
      if (row > 65_536 && row % 1_000 === 7) return `é😀${row}`;
      return `r${row}`;
    };
    const store = new SheetwriteStore(makeWorkbook(rows));
    const outcome = store.applyTransaction({
      patches: [
        {
          op: "setBlock",
          range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: rows - 1, col: 0 } },
          block: {
            rowCount: rows,
            colCount: 1,
            values: Array.from({ length: rows }, (_, row) => text_at(row)),
          },
        },
      ],
    });
    expect(outcome.status).toBe("applied");
    const mismatches: number[] = [];
    for (let row = 0; row < rows; row++) {
      if (store.getCell(addr(row, 0)).resolved !== text_at(row)) mismatches.push(row);
    }
    expect(mismatches).toEqual([]);

    store.applyTransaction({
      patches: [set_literal(addr(0, 2), "naïve ✓"), set_literal(addr(1, 2), "plain")],
    });
    expect(store.getCell(addr(0, 2)).resolved).toBe("naïve ✓");
    expect(store.getCell(addr(1, 2)).resolved).toBe("plain");

    const imported = new SheetwriteStore(makeWorkbook(3), {
      rowCount: 3,
      columns: { name: ["plain", "Zürich", "naïve"], amount: [1, 2, 3], city: ["東京", "x", "y"] },
    });
    expect([0, 1, 2].map((row) => imported.getCell(addr(row, 0)).resolved)).toEqual([
      "plain",
      "Zürich",
      "naïve",
    ]);
    expect(imported.getCell(addr(0, 2)).resolved).toBe("東京");
  });

  it("keeps styles that differ only in font family, vertical alignment, or number format apart", () => {
    const store = new SheetwriteStore(makeWorkbook(4));
    const styles: CellStyle[] = [
      { numberFormat: "0.0%" },
      { numberFormat: "0.00" },
      { fontFamily: "Calibri" },
      { fontFamily: "Georgia" },
      { verticalAlign: "top" },
      { verticalAlign: "bottom" },
    ];
    const address_of = (index: number) => ({ sheet: "s1", row: index % 4, col: index >> 2 });
    store.applyTransaction({
      patches: styles.map((style, index) => ({
        op: "set" as const,
        addr: address_of(index),
        value: { kind: "literal" as const, value: 1 },
        style,
      })),
    });

    expect(styles.map((_, index) => store.getCell(address_of(index)).style)).toEqual(styles);
  });
});

describe("paged datasource storage", () => {
  it("hydrates pages without overwriting dirty or revision-protected rich cells", () => {
    const store = paged_store(4, { chunkRows: 4, cacheBytes: 1_000_000 });
    store.loadPage("s1", 0, ALL_SOURCE_COLUMN_BANDS, [
      { name: "source zero", amount: 1, city: "A" },
      { name: "source target", amount: 2, city: "B" },
    ]);
    const literal: DocumentOp = set_literal(addr(0, 0), "local literal", { bold: true });
    const formula: DocumentOp = set_formula(addr(0, 1), "=40+2", { italic: true });
    const reference: DocumentOp = set_ref(addr(0, 2), addr(1, 0), { underline: true });
    store.applyTransaction({ patches: [literal, formula, reference] });
    store.acknowledgeOperations([literal]);

    const revision_addresses = new Set<object>();
    store.loadPage(
      "s1",
      0,
      ALL_SOURCE_COLUMN_BANDS,
      [
        { name: "stale literal", amount: 3, city: "stale ref" },
        { name: "server target", amount: 4, city: "server" },
      ],
      (address) => {
        revision_addresses.add(address);
        return address.row === 0 && address.col === 0;
      },
    );

    expect(revision_addresses.size).toBe(1);
    expect(store.getCell(addr(0, 0))).toMatchObject({
      resolved: "local literal",
      style: { bold: true },
    });
    expect(store.getFormula(addr(0, 1))).toBe("=40+2");
    expect(store.getCell(addr(0, 1))).toMatchObject({
      resolved: 42,
      style: { italic: true },
    });
    expect(store.getRefTarget(addr(0, 2))).toEqual(addr(1, 0));
    expect(store.getCell(addr(0, 2))).toMatchObject({
      resolved: "server target",
      style: { underline: true },
    });
    store.dispose();
  });

  it("hydrates disjoint bands without marking the physical holes in their bounding rectangle", () => {
    const store = paged_store(4, { chunkRows: 2, cacheBytes: 1_000_000 });
    store.loadPage(
      "s1",
      0,
      [
        { start: 0, end: 1, keys: ["name"] },
        { start: 2, end: 3, keys: ["city"] },
      ],
      [
        { name: "alpha", city: "A" },
        { name: "beta", city: null },
      ],
    );

    expect(store.areColumnsFullyLoaded("s1", 0, 2, [0])).toBe(true);
    expect(store.areColumnsFullyLoaded("s1", 0, 2, [2])).toBe(true);
    expect(store.areColumnsFullyLoaded("s1", 0, 2, [2, 0])).toBe(true);
    expect(store.areColumnsFullyLoaded("s1", 0, 2, [1])).toBe(false);
    expect(store.areColumnsFullyLoaded("s1", 0, 2, [0, 1, 2])).toBe(false);
    expect(
      store.isRangeFullyLoaded({
        sheet: "s1",
        start: { row: 0, col: 0 },
        end: { row: 1, col: 2 },
      }),
    ).toBe(false);
    expect(store.getVisibleWindow("s1", { start: 0, end: 2 }, [2, 0]).values).toEqual([
      "A",
      "alpha",
      null,
      "beta",
    ]);
    expect(store.getCellLoadState(addr(0, 1))).toBe("unloaded");
    expect(store.getCellLoadState(addr(1, 1))).toBe("unloaded");
    expect(store.getPagedStats("s1")).toMatchObject({
      chunks: 2,
      loadedCells: 4,
      dirtyCells: 0,
    });
    store.dispose();
  });

  it("rejects malformed rectangular pages atomically without marking any target cell loaded", () => {
    const store = paged_store(4, { chunkRows: 4, cacheBytes: 1_000_000 });
    const expect_row_unloaded = (row: number) => {
      for (const col of [0, 1, 2]) {
        expect(store.getCellLoadState(addr(row, col))).toBe("unloaded");
      }
    };

    expect(() =>
      store.loadPage("s1", 0, ALL_SOURCE_COLUMN_BANDS, [{ name: "missing", amount: 1 }]),
    ).toThrow(Error);
    expect_row_unloaded(0);

    expect(() =>
      store.loadPage("s1", 1, NAME_SOURCE_COLUMN_BAND, [{ name: "extra", amount: null }]),
    ).toThrow(Error);
    expect_row_unloaded(1);

    expect(() =>
      store.loadPage(
        "s1",
        2,
        [
          { start: 2, end: 3, keys: ["city"] },
          { start: 0, end: 1, keys: ["name"] },
        ],
        [{ name: "reordered", city: "C" }],
      ),
    ).toThrow(Error);
    expect_row_unloaded(2);

    expect(() =>
      store.loadPage("s1", 2, [{ start: 0, end: 1, keys: ["city"] }], [{ city: "wrong-position" }]),
    ).toThrow(Error);
    expect_row_unloaded(2);

    expect(() =>
      store.loadPage(
        "s1",
        3,
        [
          { start: 0, end: 2, keys: ["name", "amount"] },
          { start: 1, end: 3, keys: ["amount", "city"] },
        ],
        [{ name: "overlap", amount: 3, city: "D" }],
      ),
    ).toThrow(Error);
    expect_row_unloaded(3);
    expect(store.queryCapability("s1")).toEqual({
      status: "incomplete",
      loadedCells: 0,
      totalCells: 12,
    });
    store.dispose();
  });

  it("keeps whole-sheet reads and unloaded formula dependencies incomplete after a partial page", () => {
    const store = paged_store(2, { chunkRows: 2, cacheBytes: 1_000_000 });
    store.loadPage(
      "s1",
      0,
      [{ start: 1, end: 2, keys: ["amount"] }],
      [{ amount: 10 }, { amount: null }],
    );

    expect(store.areColumnsFullyLoaded("s1", 0, 2, [1])).toBe(true);
    expect(store.areColumnsFullyLoaded("s1", 0, 2, [0, 1, 2])).toBe(false);
    expect(store.queryCapability("s1")).toEqual({
      status: "incomplete",
      loadedCells: 2,
      totalCells: 6,
    });
    expect(() => store.aggregate("s1", 1, "sum")).toThrow(IncompleteDataError);
    expect(() => store.exportSnapshot()).toThrow(IncompleteDataError);

    store.applyTransaction({
      patches: [set_formula(addr(0, 2), "=A1")],
    });
    expect(store.getCell(addr(0, 2)).resolved).toBe("#GETTING_DATA");
    expect(store.queryCapability("s1").status).toBe("incomplete");
    expect(() => store.exportSnapshot()).toThrow(IncompleteDataError);
    store.dispose();
  });

  it("rejects style remapping across loading cells before crossing the WASM boundary", () => {
    const store = paged_store(4, { chunkRows: 2, cacheBytes: 1_000_000 });
    const range = {
      sheet: "s1",
      start: { row: 0, col: 0 },
      end: { row: 3, col: 2 },
    };
    store.resetRangeMutationAllocationStats();
    expect(
      store.applyTransaction({
        patches: [{ op: "setRangeStyle", range, style: { bold: true } }],
      }),
    ).toMatchObject({ status: "noop", reason: "incomplete-data" });
    expect(store.getRangeMutationAllocationStats()).toMatchObject({
      documentOperations: 0,
      ffiCalls: 0,
      maxTransferredArrayLength: 0,
    });

    store.loadPage("s1", 0, ALL_SOURCE_COLUMN_BANDS, [
      { name: "a", amount: 1, city: "A" },
      { name: "b", amount: 2, city: "B" },
      { name: "c", amount: 3, city: "C" },
      { name: "d", amount: 4, city: "D" },
    ]);
    store.resetRangeMutationAllocationStats();
    expect(
      store.applyTransaction({
        patches: [{ op: "setRangeStyle", range, style: { bold: true } }],
      }).status,
    ).toBe("applied");
    expect(store.getRangeMutationAllocationStats()).toMatchObject({
      distinctStyleIds: 1,
      maxTransferredArrayLength: 1,
    });
    store.dispose();
  });

  it("rejects store options that cannot work together with a typed failure", () => {
    const data = { columns: [new Float64Array(0)], rowCount: 0 } as never;

    expect(() => new SheetwriteStore(makeWorkbook(2), data, { storage: "paged" })).toThrow(
      expect.objectContaining({ code: "invalid-argument", operation: "store" }),
    );
  });

  it("acknowledges matching sparse runs without cleaning newer values, sources or styles", () => {
    const store = paged_store(12);
    const range = { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 11, col: 1 } };
    const cells = Array.from({ length: 12 }, (_, row_offset) => ({
      rowOffset: row_offset,
      colOffset: 0,
      value: { kind: "literal" as const, value: row_offset },
      style: { bold: true },
    }));
    const operation: DocumentOp = { op: "setRange", range, cells };
    store.applyTransaction({ patches: [operation] });
    store.applyTransaction({
      patches: [
        set_literal(addr(3, 1), 300, { bold: true }),
        set_formula(addr(7, 1), "=7", { bold: true }),
        set_ref(addr(8, 1), addr(0, 1), { bold: true }),
        set_literal(addr(9, 1), 9, { italic: true }),
      ],
    });

    store.acknowledgeOperations([{ ...operation, cells: [...cells, ...cells.slice(0, 1)] }]);
    expect(store.getPagedStats("s1").dirtyCells).toBe(4);
    for (let row = 0; row < 12; row++) {
      expect(store.getCellLoadState(addr(row, 1))).toBe(
        [3, 7, 8, 9].includes(row) ? "local-edit" : "loaded-value",
      );
    }
    expect(store.getCell(addr(3, 1)).resolved).toBe(300);
    expect(store.getFormula(addr(7, 1))).toBe("=7");
    expect(store.getRefTarget(addr(8, 1))).toEqual(addr(0, 1));
    store.dispose();
  });

  for (const mode of ["set", "setRange"] as const) {
    it(`counts existing and duplicate sparse ${mode} targets once at the dirty limit`, () => {
      const store = paged_store(1_200, { dirtyCellLimit: 1_100 });
      const patches_for = (count: number, distinct: number): DocumentOp[] => {
        const cells = Array.from({ length: count }, (_, index) => ({
          rowOffset: index % distinct,
          colOffset: 0,
          value: { kind: "literal" as const, value: index },
        }));
        return mode === "setRange"
          ? [cells.slice(0, distinct), cells.slice(distinct)]
              .filter((batch) => batch.length > 0)
              .map((batch) => ({
                op: "setRange" as const,
                range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1_199, col: 0 } },
                cells: batch,
              }))
          : cells.map((cell) => ({ op: "set", addr: addr(cell.rowOffset, 0), value: cell.value }));
      };
      store.applyTransaction({ patches: patches_for(100, 100) });
      let events = 0;
      store.on("change", () => {
        events += 1;
      });

      expect(store.applyTransaction({ patches: patches_for(1_200, 1_100) }).status).toBe("applied");
      expect(store.getPagedStats("s1").dirtyCells).toBe(1_100);
      expect(events).toBe(1);
      expect(store.applyTransaction({ patches: patches_for(1_200, 1_101) })).toMatchObject({
        status: "rejected",
        issues: [
          { kind: "resource-limit", resource: "paged-dirty-cells", actual: 1_101, max: 1_100 },
        ],
      });
      expect(store.getPagedStats("s1").dirtyCells).toBe(1_100);
      expect(events).toBe(1);
      expect(store.getCellLoadState(addr(1_100, 0))).toBe("unloaded");
      store.dispose();
    });
  }

  it("recomputes formulas and references after unloaded dependencies arrive", () => {
    const store = paged_store(6000, { cacheBytes: 2_000_000 });
    store.applyTransaction({
      patches: [set_formula(addr(0, 2), "=B5001+1"), set_ref(addr(1, 2), addr(5000, 1))],
    });
    expect(store.getCell(addr(0, 2)).resolved).toBe("#GETTING_DATA");
    expect(store.getCell(addr(1, 2)).resolved).toBe("#GETTING_DATA");
    expect(store.getCellLoadState(addr(0, 2))).toBe("local-edit");
    expect(store.getCellLoadState(addr(1, 2))).toBe("local-edit");

    store.loadPage("s1", 5000, ALL_SOURCE_COLUMN_BANDS, [{ name: null, amount: 41, city: null }]);
    expect(store.getCell(addr(0, 2)).resolved).toBe(42);
    expect(store.getCell(addr(1, 2)).resolved).toBe(41);
    expect(store.getCellLoadState(addr(0, 2))).toBe("local-edit");
    expect(store.getCellLoadState(addr(1, 2))).toBe("local-edit");
    store.dispose();
  });

  it("rejects dirty-capacity overflow atomically before formula/ref bookkeeping or events", () => {
    const store = paged_store(4, { chunkRows: 4, cacheBytes: 1024, dirtyCellLimit: 1 });
    let events = 0;
    store.on("change", () => {
      events += 1;
    });

    const rejected = store.applyTransaction({
      patches: [set_formula(addr(0, 0), "=1+1"), set_ref(addr(1, 0), addr(2, 0))],
    });
    expect(rejected).toMatchObject({
      status: "rejected",
      epoch: 0,
      issues: [{ kind: "resource-limit", resource: "paged-dirty-cells", actual: 2, max: 1 }],
    });
    expect(store.getFormula(addr(0, 0))).toBeNull();
    expect(store.getRefTarget(addr(1, 0))).toBeNull();
    expect(store.getPagedStats("s1").dirtyCells).toBe(0);
    expect(events).toBe(0);

    const applied = store.applyTransaction({
      patches: [set_formula(addr(0, 0), "=1+1")],
    });
    expect(applied).toMatchObject({ status: "applied", epoch: 1 });
    const second_rejected = store.applyTransaction({
      patches: [set_ref(addr(1, 0), addr(2, 0))],
    });
    expect(second_rejected).toMatchObject({ status: "rejected", epoch: 1 });
    expect(store.getFormula(addr(0, 0))).toBe("=1+1");
    expect(store.getRefTarget(addr(1, 0))).toBeNull();
    expect(store.getPagedStats("s1").dirtyCells).toBe(1);
    expect(events).toBe(1);
    store.dispose();
  });
});
it("bounds hostile bulk ranges before enumeration or WASM mutation", () => {
  const store = paged_store(1_000_000, { dirtyCellLimit: 1 });
  const cyclic: Record<string, unknown> = { op: "set" };
  cyclic.self = cyclic;
  const throwing_accessor = Object.defineProperty({}, "op", {
    enumerable: true,
    get: () => {
      throw new Error("hostile getter");
    },
  });
  const throwing_addr = Object.defineProperty(
    { op: "set", value: { kind: "literal", value: 1 } },
    "addr",
    {
      enumerable: true,
      get: () => {
        throw new Error("hostile addr getter");
      },
    },
  );
  const throwing_row = Object.defineProperty({ sheet: "s1", col: 0 }, "row", {
    enumerable: true,
    get: () => {
      throw new Error("hostile row getter");
    },
  });
  const throwing_start_row = Object.defineProperty({ col: 0 }, "row", {
    enumerable: true,
    get: () => {
      throw new Error("hostile range row getter");
    },
  });
  const throwing_range_row = {
    op: "setRangeStyle",
    range: {
      sheet: "s1",
      start: throwing_start_row,
      end: { row: 0, col: 0 },
    },
    style: { bold: true },
  };

  for (const patch of [
    1,
    { op: "setRangeStyle", range: {}, style: { bold: true } },
    set_literal(addr(0, 0), Number.NaN),
    cyclic,
    throwing_accessor,
    throwing_addr,
    { op: "set", addr: throwing_row, value: { kind: "literal", value: 1 } },
    throwing_range_row,
  ] as const) {
    expect(
      store.applyTransaction({
        patches: [patch as unknown as DocumentOp],
      }),
    ).toMatchObject({
      status: "rejected",
      epoch: 0,
      issues: [{ kind: "invalid-operation", operationIndex: 0 }],
    });
  }

  const malformed = store.applyTransaction({
    patches: [
      {
        op: "setBlock",
        range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
        block: { rowCount: 0xffff_ffff, colCount: 1, values: [] },
      } as DocumentOp,
    ],
  });
  expect(malformed).toMatchObject({
    status: "rejected",
    epoch: 0,
    issues: [{ kind: "invalid-operation", operationIndex: 0 }],
  });

  const started = performance.now();
  const huge = store.applyTransaction({
    patches: [
      {
        op: "clearRange",
        range: {
          sheet: "s1",
          start: { row: 0, col: 0 },
          end: { row: 0xffff_ffff, col: 0 },
        },
      },
    ],
  });
  expect(performance.now() - started).toBeLessThan(100);
  expect(huge).toMatchObject({
    status: "rejected",
    epoch: 0,
    issues: [{ kind: "resource-limit", resource: "paged-dirty-cells", max: 1 }],
  });
  expect(store.getRangeMutationAllocationStats()).toMatchObject({
    documentOperations: 0,
    ffiCalls: 0,
  });
  store.dispose();
});

it("rejects unknown operation and reference sheets before policy or engine access", () => {
  const store = paged_store(4);
  const missing = "missing";
  const range = {
    sheet: missing,
    start: { row: 0, col: 0 },
    end: { row: 0, col: 0 },
  };
  const operations: DocumentOp[] = [
    {
      op: "setRange",
      range,
      cells: [{ rowOffset: 0, colOffset: 0, value: { kind: "literal", value: 1 } }],
    },
    {
      op: "setBlock",
      range,
      block: { rowCount: 1, colCount: 1, values: [1] },
    },
    { op: "setRangeStyle", range, style: { bold: true } },
    { op: "clearRange", range },
    { op: "addRows", sheet: missing, at: 0, count: 1 },
    {
      op: "set",
      addr: { sheet: missing, row: 0, col: 0 },
      value: { kind: "formula", src: "=1+1" },
    },
    {
      op: "set",
      addr: addr(0, 0),
      value: { kind: "ref", target: { sheet: missing, row: 0, col: 0 } },
    },
    {
      op: "setRange",
      range: { ...range, sheet: "s1" },
      cells: [
        {
          rowOffset: 0,
          colOffset: 0,
          value: { kind: "ref", target: { sheet: missing, row: 0, col: 0 } },
        },
      ],
    },
    {
      op: "setBlock",
      range: { ...range, sheet: "s1" },
      block: {
        rowCount: 1,
        colCount: 1,
        values: [null],
        refs: [[0, { sheet: missing, row: 0, col: 0 }]],
      },
    },
  ];
  for (const operation of operations) {
    expect(store.applyTransaction({ patches: [operation] })).toMatchObject({
      status: "rejected",
      epoch: 0,
      issues: [{ kind: "invalid-operation", operationIndex: 0 }],
    });
  }
  expect(store.getCellLoadState(addr(0, 0))).toBe("unloaded");
  store.dispose();
});

it.each([
  ["already on the sheet", true, 1, 0],
  ["the transaction creates", false, 0, 1],
] as const)(
  "rejects a sheet removal whose refs %s pass the reference simulation limit",
  (_name, existing, epoch, maps_materialized) => {
    const store = new SheetwriteStore(with_second_sheet(4), undefined, {
      storage: "paged",
      referenceSimulationLimit: 1,
    });
    const refs = [0, 1].map((row) => set_ref(addr(row, 0), addr(2, 1)));
    if (existing) {
      expect(store.applyTransaction({ patches: refs }, { source: "remote" })).toMatchObject({
        status: "applied",
      });
    }
    store.resetRangeMutationAllocationStats();

    const outcome = store.applyTransaction({
      patches: [
        ...(existing ? [set_literal(addr(3, 0), "local")] : refs),
        { op: "removeSheet", sheet: "s2" },
      ],
    });
    expect(outcome).toMatchObject({
      status: "rejected",
      epoch,
      issues: [
        {
          kind: "resource-limit",
          resource: "paged-reference-simulation",
          actual: 2,
          max: 1,
        },
      ],
    });
    expect(store.getRangeMutationAllocationStats()).toMatchObject({
      admissionReferenceEntriesScanned: 0,
      admissionReferenceMapsMaterialized: maps_materialized,
    });
    expect(store.getPagedStats("s1").dirtyCells).toBe(0);
    store.dispose();
  },
);

it("keeps virtual sheet membership aligned when addSheet snapshots are semantically invalid", () => {
  const base_sheet = {
    id: "s2",
    name: "Second",
    order: 1,
    rowCount: 2,
    columns: [{ key: "value", header: "Value", width: 100, type: "text" as const }],
    cells: [],
  };
  const invalid_sheets = [
    {
      ...base_sheet,
      columns: [
        ...base_sheet.columns,
        { key: "value", header: "Duplicate", width: 100, type: "text" as const },
      ],
    },
    { ...base_sheet, order: 2 },
    { ...base_sheet, frozenRows: 3 },
  ];
  const expected_codes = ["invalid-sheet", "invalid-position", "invalid-sheet"] as const;
  for (const [index, sheet] of invalid_sheets.entries()) {
    const store = paged_store(4);
    const outcome = store.applyTransaction({
      patches: [
        { op: "addSheet", sheet },
        {
          op: "setRange",
          range: { sheet: "s2", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
          cells: [{ rowOffset: 0, colOffset: 0, value: { kind: "literal", value: "unsafe" } }],
        },
      ],
    });
    expect(outcome).toMatchObject({
      status: "rejected",
      epoch: 0,
      issues: [{ kind: "sheet-lifecycle", code: expected_codes[index], operationIndex: 0 }],
    });
    expect(store.getWorkbook().sheets.map((candidate) => candidate.id)).toEqual(["s1"]);
    store.dispose();
  }
});

it("keeps lifecycle names aligned when rename collides with another sheet id", () => {
  const workbook = with_second_sheet(4);
  const store = new SheetwriteStore(workbook, undefined, { storage: "paged" });
  const outcome = store.applyTransaction({
    patches: [
      { op: "renameSheet", sheet: "s1", name: "s2" },
      {
        op: "addSheet",
        sheet: {
          id: "s3",
          name: "Sheet 1",
          order: 2,
          rowCount: 1,
          columns: [{ key: "value", header: "Value", width: 100, type: "text" }],
          cells: [],
        },
      },
      set_literal(at("s3", 0, 0), "unsafe"),
    ],
  });
  expect(outcome).toMatchObject({ status: "applied", epoch: 1 });
  expect(store.getWorkbook().sheets.map((sheet) => [sheet.id, sheet.name])).toEqual([
    ["s1", "s2"],
    ["s2", "Second"],
    ["s3", "Sheet 1"],
  ]);
  expect(store.getCell({ sheet: "s3", row: 0, col: 0 }).resolved).toBe("unsafe");
  store.dispose();
});

describe("validation, protection, and notes metadata", () => {
  it("applies reject, warn, and partial validation policy at the transaction boundary", () => {
    const workbook = makeWorkbook(4);
    workbook.sheets[0]!.validationRules = [
      {
        id: "amount-limit",
        range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
        condition: { kind: "number", comparison: { operator: "between", min: 0, max: 10 } },
        policy: "reject",
        allowBlank: false,
      },
    ];
    const atomic = new SheetwriteStore(workbook);
    const rejected = atomic.applyTransaction({
      patches: [set_literal(addr(0, 1), 20), set_literal(addr(0, 0), "kept out")],
    });
    expect(rejected.status).toBe("rejected");
    expect(rejected.status === "rejected" ? rejected.issues : []).toMatchObject([
      { kind: "validation", ruleId: "amount-limit", operationIndex: 0 },
    ]);
    expect(atomic.getCell(addr(0, 0)).resolved).toBeNull();

    atomic.applyTransaction({
      patches: [
        {
          op: "setValidationRule",
          sheet: "s1",
          rule: { ...workbook.sheets[0]!.validationRules![0]!, policy: "warn" },
        },
      ],
    });
    const warned = atomic.applyTransaction({
      patches: [set_literal(addr(0, 1), 20)],
    });
    expect(warned.status).toBe("applied");
    expect(warned.status === "applied" ? warned.warnings : []).toMatchObject([
      { kind: "validation", ruleId: "amount-limit" },
    ]);
    expect(atomic.getCell(addr(0, 1)).resolved).toBe(20);
    atomic.dispose();
    workbook.sheets[0]!.validationRules![0]!.policy = "reject";

    const partial = new SheetwriteStore(workbook, undefined, { mutationPolicy: "partial" });
    const outcome = partial.applyTransaction({
      patches: [set_literal(addr(1, 1), -1), set_literal(addr(1, 0), "applied")],
    });
    expect(outcome.status).toBe("applied");
    expect(outcome.status === "applied" ? outcome.transaction.patches : []).toHaveLength(1);
    expect(outcome.status === "applied" ? outcome.rejections : []).toHaveLength(1);
    expect(partial.getCell(addr(1, 1)).resolved).toBeNull();
    expect(partial.getCell(addr(1, 0)).resolved).toBe("applied");

    const clear = partial.applyTransaction({
      patches: [
        {
          op: "clearRange",
          range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
        },
      ],
    });
    const clear_issues =
      clear.status === "rejected"
        ? clear.issues
        : clear.status === "applied"
          ? (clear.rejections ?? [])
          : [];
    expect(clear_issues).toMatchObject([{ ruleId: "amount-limit" }]);
    partial.dispose();
  });

  it("revalidates resource and address limits after permission callbacks mutate live operations", () => {
    const max_encoded_bytes = 256;
    for (const mutation of ["payload", "address"] as const) {
      const workbook = makeWorkbook(3);
      const sheet = workbook.sheets[0];
      if (!sheet) throw new Error("fixture is missing its sheet");
      sheet.protectedRanges = [
        {
          id: "locked",
          range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
        },
      ];
      const store = new SheetwriteStore(workbook, undefined, {
        transactionResourceLimits: { maxEncodedBytes: max_encoded_bytes },
      });
      store.setProtectionResolver(({ operation }) => {
        if (operation.op === "set" && operation.value.kind === "literal") {
          if (mutation === "payload") operation.value.value = "x".repeat(max_encoded_bytes * 2);
          else operation.addr.sheet = "missing-sheet";
        }
        return "allow";
      });
      try {
        const result = store.applyTransaction({
          patches: [set_literal(addr(0, 0), "small")],
        });
        expect(result.status).toBe("rejected");
        expect(store.getCell(addr(0, 0)).resolved).toBeNull();
      } finally {
        store.dispose();
      }
    }
  });

  it("uses the callback-revised restore payload and rejects revised invalid envelopes atomically", () => {
    for (const mutation of ["replacement", "bytes", "sheet"] as const) {
      const workbook = makeWorkbook(3);
      const sheet = workbook.sheets[0];
      if (!sheet) throw new Error("fixture is missing its sheet");
      const range = { sheet: sheet.id, start: { row: 0, col: 0 }, end: { row: 0, col: 0 } };
      sheet.protectedRanges = [{ id: "locked", range }];
      const restore = encodeRestoreBlock(range, { rowCount: 1, colCount: 1, values: [11] });
      const replacement = encodeRestoreBlock(range, { rowCount: 1, colCount: 1, values: [29] });
      const store = new SheetwriteStore(workbook);
      store.setProtectionResolver(({ operation }) => {
        if (operation.op === "restoreBlock") {
          if (mutation === "replacement") Object.assign(operation, replacement);
          else if (mutation === "bytes")
            Object.assign(operation, { decodedBytes: operation.decodedBytes + 1 });
          else operation.range.sheet = "missing-sheet";
        }
        return "allow";
      });
      try {
        const result = store.applyTransaction({ patches: [restore] });
        expect(result.status).toBe(mutation === "replacement" ? "applied" : "rejected");
        expect(store.getCell(addr(0, 0)).resolved).toBe(mutation === "replacement" ? 29 : null);
      } finally {
        store.dispose();
      }
    }
  });

  it("denies protected local mutations by default and delegates permission to the host", () => {
    const workbook = makeWorkbook(3);
    workbook.sheets[0]!.protectedRanges = [
      {
        id: "locked",
        label: "Locked cells",
        range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
      },
    ];
    const store = new SheetwriteStore(workbook);
    const denied = store.applyTransaction({
      patches: [set_literal(addr(0, 0), "blocked")],
    });
    expect(denied.status).toBe("rejected");
    expect(denied.status === "rejected" ? denied.issues : []).toMatchObject([
      { kind: "protection", protectedRangeId: "locked", operationIndex: 0 },
    ]);

    const requests: string[] = [];
    store.setProtectionResolver((request) => {
      requests.push(`${request.commitReason}:${request.protectedRange.id}`);
      return "allow";
    });
    expect(
      store.applyTransaction(
        {
          patches: [set_literal(addr(0, 0), "allowed")],
        },
        { commitReason: "edit-enter" },
      ).status,
    ).toBe("applied");
    expect(requests).toEqual(["edit-enter:locked"]);

    store.setProtectionResolver(() => "deny");
    expect(
      store.applyTransaction(
        {
          patches: [set_literal(addr(0, 1), "server")],
        },
        { source: "remote" },
      ).status,
    ).toBe("applied");
    store.dispose();
  });

  describe("a resolver that answers retry-rows", () => {
    const rows = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 4, col: 0 } };
    const kept = ["kept 0", "kept 1", "kept 2", "kept 3", "kept 4"];
    const lock_rows =
      (locked: readonly number[]): ProtectionResolver =>
      (request) => {
        const range = "range" in request.operation ? request.operation.range : null;
        if (!range) return "deny";
        if (range.start.row !== range.end.row) return "retry-rows";
        return locked.includes(range.start.row) ? "deny" : "allow";
      };
    const store_with_rows = (protections = [{ id: "rows", range: rows }]): SheetwriteStore => {
      const workbook = makeWorkbook(5);
      workbook.sheets[0]!.protectedRanges = protections;
      const store = new SheetwriteStore(workbook);
      store.applyTransaction(
        { patches: kept.map((value, row) => set_literal(addr(row, 0), value)) },
        { source: "remote" },
      );
      return store;
    };
    const column = (store: SheetwriteStore) =>
      kept.map((_, row) => store.getCell(addr(row, 0)).resolved);
    const denied = (...spans: Array<[number, number]>) =>
      spans.map(([start, end]) => ({
        kind: "protection",
        protectedRangeId: "rows",
        range: { start: { row: start, col: 0 }, end: { row: end, col: 0 } },
      }));
    const paste: DocumentOp = {
      op: "setBlock",
      range: rows,
      block: { rowCount: 5, colCount: 1, values: ["a", "b", "c", "d", "e"] },
    };

    it.each<[string, DocumentOp, CommitReason, number[], CellScalar[], Array<[number, number]>]>([
      ["a paste, middle row", paste, "paste", [2], ["a", "b", "kept 2", "d", "e"], [[2, 2]]],
      ["a paste, first row", paste, "paste", [0], ["kept 0", "b", "c", "d", "e"], [[0, 0]]],
      ["a paste, last row", paste, "paste", [4], ["a", "b", "c", "d", "kept 4"], [[4, 4]]],
      [
        "a paste, alternate rows",
        paste,
        "paste",
        [1, 3],
        ["a", "kept 1", "c", "kept 3", "e"],
        [
          [1, 1],
          [3, 3],
        ],
      ],
      [
        "a formula paste",
        {
          ...paste,
          block: {
            ...(paste as Extract<DocumentOp, { op: "setBlock" }>).block,
            formulas: [
              [0, "=1+1"],
              [2, "=2+2"],
              [4, "=3+3"],
            ],
          },
        },
        "paste",
        [2],
        [2, "b", "kept 2", "d", 6],
        [[2, 2]],
      ],
      [
        "a sparse range write",
        {
          op: "setRange",
          range: rows,
          cells: [0, 2, 4].map((row) => ({
            rowOffset: row,
            colOffset: 0,
            value: { kind: "literal" as const, value: `r${row}` },
          })),
        },
        "api",
        [2, 3],
        ["r0", "kept 1", "kept 2", "kept 3", "r4"],
        [[2, 2]],
      ],
      [
        "a clear",
        { op: "clearRange", range: rows },
        "clear",
        [0, 1],
        ["kept 0", "kept 1", null, null, null],
        [[0, 1]],
      ],
    ])(
      "writes the allowed rows of %s under the partial policy",
      (_name, operation, reason, locked, expected, spans) => {
        const store = store_with_rows();
        store.setProtectionResolver(lock_rows(locked), "partial");

        const result = store.applyTransaction({ patches: [operation] }, { commitReason: reason });

        expect(result.status === "applied" ? result.rejections : result).toMatchObject(
          denied(...spans),
        );
        expect(column(store)).toEqual(expected);
        store.dispose();
      },
    );

    it("reports each protected range's own denied rows", () => {
      const store = store_with_rows([
        { id: "rows", range: rows },
        { id: "lower", range: { ...rows, start: { row: 2, col: 0 } } },
      ]);
      store.setProtectionResolver((request) => {
        const range = "range" in request.operation ? request.operation.range : null;
        if (!range) return "deny";
        if (range.start.row !== range.end.row) return "retry-rows";
        const locked = request.protectedRange.id === "rows" ? [1] : [1, 2, 3];
        return locked.includes(range.start.row) ? "deny" : "allow";
      }, "partial");

      const result = store.applyTransaction({ patches: [paste] }, { commitReason: "paste" });

      expect(result.status === "applied" ? result.rejections : result).toMatchObject([
        { protectedRangeId: "rows", range: { start: { row: 1 }, end: { row: 1 } } },
        { protectedRangeId: "lower", range: { start: { row: 2 }, end: { row: 3 } } },
      ]);
      expect(column(store)).toEqual(["a", "kept 1", "kept 2", "kept 3", "e"]);
      store.dispose();
    });

    it("keeps validation warnings of the rows it writes only", () => {
      const store = store_with_rows();
      store.applyTransaction(
        {
          patches: [
            {
              op: "setValidationRule",
              sheet: "s1",
              rule: {
                id: "short",
                range: rows,
                condition: { kind: "textLength", comparison: { operator: "lessThan", value: 2 } },
                policy: "warn",
                allowBlank: true,
              },
            },
          ],
        },
        { source: "remote" },
      );
      store.setProtectionResolver(lock_rows([2]), "partial");

      const result = store.applyTransaction(
        {
          patches: [
            {
              op: "setRange",
              range: rows,
              cells: [0, 2].map((row) => ({
                rowOffset: row,
                colOffset: 0,
                value: { kind: "literal" as const, value: "too long" },
              })),
            },
          ],
        },
        { commitReason: "api" },
      );

      expect(result.status === "applied" ? result.warnings : result).toMatchObject([
        { kind: "validation", addr: { row: 0 } },
      ]);
      store.dispose();
    });
  });

  it("serializes and structurally rebases validation, protection, and note metadata", () => {
    const workbook = makeWorkbook(4);
    workbook.sheets[0]!.validationRules = [
      {
        id: "choices",
        range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
        condition: { kind: "list", values: ["A", "B"] },
        policy: "reject",
      },
    ];
    workbook.sheets[0]!.protectedRanges = [
      {
        id: "protected",
        range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 2, col: 1 } },
      },
    ];
    workbook.sheets[0]!.notes = [{ addr: addr(2, 2), text: "Review this value" }];
    const store = new SheetwriteStore(workbook);
    store.setProtectionResolver(() => "allow");

    store.applyTransaction({
      patches: [{ op: "addRows", sheet: "s1", at: 1, count: 1 }],
    });
    const sheet = store.getWorkbook().sheets[0]!;
    expect(sheet.validationRules![0]!.range).toMatchObject({
      start: { row: 2, col: 0 },
      end: { row: 3, col: 0 },
    });
    expect(sheet.protectedRanges![0]!.range).toMatchObject({
      start: { row: 2, col: 1 },
      end: { row: 3, col: 1 },
    });
    expect(sheet.notes).toEqual([{ addr: addr(3, 2), text: "Review this value" }]);

    const snapshot = store.exportSnapshot();
    expect(validateWorkbookSnapshot(snapshot).ok).toBe(true);
    const restored = SheetwriteStore.fromSnapshot(JSON.parse(JSON.stringify(snapshot)));
    expect(restored.getWorkbook().sheets[0]!.validationRules).toEqual(sheet.validationRules);
    expect(restored.getWorkbook().sheets[0]!.protectedRanges).toEqual(sheet.protectedRanges);
    expect(restored.getWorkbook().sheets[0]!.notes).toEqual(sheet.notes);
    restored.dispose();
    store.dispose();
  });
});

describe("transaction resource ingress", () => {
  it("rejects local and remote count overflow before policy, state, epoch, or events", () => {
    const workbook = makeWorkbook(4);
    workbook.sheets[0]!.protectedRanges = [
      {
        id: "all",
        range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 2 } },
      },
    ];
    let policy_calls = 0;
    const limits = resolveTransactionResourceLimits({ maxOperations: 1 });
    const store = new SheetwriteStore(workbook, undefined, {
      transactionResourceLimits: limits,
      protectionResolver: () => {
        policy_calls += 1;
        return "allow";
      },
    });
    const events: ChangeEvent[] = [];
    store.on("change", (event) => events.push(event));

    const accepted = store.applyTransaction({ patches: [set_literal(addr(0, 0), "accepted")] });
    expect(accepted.status).toBe("applied");
    if (accepted.status !== "applied") throw new Error("count-limit transaction rejected");
    expect(validateTransactionResources(accepted.transaction.patches, limits).ok).toBe(true);
    expect(policy_calls).toBe(1);
    policy_calls = 0;

    const oversized_patches = [
      set_literal(addr(1, 0), "blocked"),
      set_literal(addr(2, 0), "also blocked"),
    ];
    const local = store.applyTransaction({ patches: oversized_patches });
    expect(local).toMatchObject({
      status: "rejected",
      epoch: 1,
      issues: [
        {
          kind: "resource-limit",
          severity: "error",
          resource: "operations",
          actual: 2,
          max: 1,
        },
      ],
    });
    expect(policy_calls).toBe(0);
    expect(events).toHaveLength(1);
    expect(store.getCell(addr(1, 0)).resolved).toBeNull();
    expect(store.getCell(addr(2, 0)).resolved).toBeNull();

    const remote = store.applyTransaction({ patches: oversized_patches }, { source: "remote" });
    expect(remote).toMatchObject({ status: "rejected", epoch: 1 });
    expect(events).toHaveLength(1);
    expect(store.getCell(addr(1, 0)).resolved).toBeNull();

    const accepted_remote = store.applyTransaction(
      { patches: [set_literal(addr(1, 0), "remote")] },
      { source: "remote" },
    );
    expect(accepted_remote.status).toBe("applied");
    expect(events).toHaveLength(2);
    expect(events[1]).toMatchObject({ epoch: 2, source: "remote" });
    expect(store.getCell(addr(1, 0)).resolved).toBe("remote");
    store.dispose();
  });
});
