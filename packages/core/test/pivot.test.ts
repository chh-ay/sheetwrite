import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import {
  type Column,
  type DocumentOp,
  type Grid,
  initSheetwrite,
  MemoryPersistenceAdapter,
  type PivotDefinition,
  releaseEngineMemory,
  SheetwriteStore,
  type Range,
  validateWorkbookSnapshot,
  type Workbook,
  type WorkbookSnapshot,
  type WorkbookTable,
} from "../src/index.js";
import { gridFromSnapshot } from "../src/persistence.js";
import { rebaseDocumentOperations, SyncCoordinator } from "../src/sync-entry.js";
import { installCanvasTestStubs } from "../src/testing.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;
beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});
afterEach(() => restore_stubs());

const columns = (count: number): Column[] =>
  Array.from({ length: count }, (_, index) => ({
    key: `c${index}`,
    header: `C${index}`,
    width: 80,
  }));

const sales_table = (): WorkbookTable => ({
  id: "t-sales",
  name: "Sales",
  range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 4, col: 2 } },
  columns: [
    { id: "region", name: "Region" },
    { id: "year", name: "Year" },
    { id: "amount", name: "Amount" },
  ],
  headerRow: true,
  totalsRow: false,
});

/** A pivot on "report" summarizing data!A1:C6 (header row 0). */
const range_pivot = (overrides: Partial<PivotDefinition> = {}): PivotDefinition => ({
  id: "p-range",
  name: "By region",
  source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 5, col: 2 } } },
  anchor: { row: 2, col: 1 },
  rows: [0],
  columns: [1],
  values: [{ field: 2, aggregation: "SUM", name: "Total" }],
  filters: [{ field: 0, only: ["East", 3, true, null] }],
  sort: [{ axis: "rows", field: 0, descending: true }],
  rowTotals: false,
  layout: "tabular",
  ...overrides,
});

const table_pivot = (): PivotDefinition => ({
  id: "p-table",
  name: "Table pivot",
  source: { table: "t-sales" },
  anchor: { row: 10, col: 0 },
  rows: [0],
  columns: [],
  values: [{ field: 2, aggregation: "DISTINCTCOUNT" }],
});

const workbook = (pivots: PivotDefinition[] = []): Workbook => ({
  activeSheet: "report",
  sheets: [
    { id: "report", name: "Report", rowCount: 20, columns: columns(6), pivots },
    { id: "data", name: "Data", rowCount: 10, columns: columns(4), tables: [sales_table()] },
  ],
});

const snapshot = (pivots: PivotDefinition[] = [range_pivot()]): WorkbookSnapshot => ({
  schemaVersion: 2,
  workbook: { activeSheet: "report" },
  // The report sheet comes first, so its pivot refers forward to "data".
  sheets: workbook(pivots).sheets.map((sheet, order) => ({
    id: sheet.id,
    name: sheet.name,
    order,
    rowCount: sheet.rowCount,
    columns: sheet.columns,
    ...(sheet.tables ? { tables: sheet.tables } : {}),
    ...(sheet.pivots?.length ? { pivots: sheet.pivots } : {}),
    cells: [],
  })),
});

const grids: Grid[] = [];
const mount_grid = (pivots: PivotDefinition[]): Grid => {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = buildGrid(host, { workbook: structuredClone(workbook(pivots)) });
  grids.push(grid);
  return grid;
};
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
});

const only_pivot = (grid: Grid, id: string): PivotDefinition => {
  const pivot = grid.getPivots().find((candidate) => candidate.id === id);
  if (!pivot) throw new Error(`pivot ${id} is missing`);
  return pivot;
};

describe("pivot definitions in snapshots", () => {
  it("opens with a pivot whose table is gone, and tells it", () => {
    const base = snapshot([table_pivot()]);
    const broken: WorkbookSnapshot = {
      ...base,
      sheets: base.sheets.map((sheet) => (sheet.tables ? { ...sheet, tables: [] } : sheet)),
    };

    const checked = validateWorkbookSnapshot(broken);
    if (!checked.ok) throw new Error(checked.errors.map(({ message }) => message).join(" "));
    expect(checked.repairs?.map(({ path }) => path)).toContain("sheets[0].pivots[0].source.table");
    expect(checked.value.sheets[0]?.pivots?.[0]?.source).toEqual({
      table: "t-sales",
      invalid: true,
    });
    SheetwriteStore.fromSnapshot(broken).dispose?.();
  });

  it("round-trips forward cross-sheet, table and invalid sources and update options through a store snapshot", () => {
    const invalid = range_pivot({
      id: "p-invalid",
      anchor: { row: 15, col: 0 },
      source: {
        range: { sheet: "gone", start: { row: 0, col: 0 }, end: { row: 3, col: 9 } },
        invalid: true,
      },
      autofitColumns: false,
      preserveFormatting: false,
    });
    const input = snapshot([range_pivot(), table_pivot(), invalid]);

    const checked = validateWorkbookSnapshot(input);
    expect(checked.ok).toBe(true);

    const store = SheetwriteStore.fromSnapshot(input);
    try {
      const exported = store.exportSnapshot();
      const reloaded = validateWorkbookSnapshot(exported);
      if (!reloaded.ok) throw new Error("exported snapshot must validate");
      const by_id = (pivots: readonly PivotDefinition[] = []) =>
        [...pivots].sort((left, right) => left.id.localeCompare(right.id));
      expect(by_id(reloaded.value.sheets[0]?.pivots)).toEqual(
        by_id([range_pivot(), table_pivot(), invalid]),
      );
    } finally {
      store.dispose();
    }
  });

  it.each([
    [
      "a pivot ID used on two sheets",
      (input: WorkbookSnapshot) => {
        const data = input.sheets[1];
        if (!data) throw new Error("data sheet");
        data.pivots = [range_pivot({ anchor: { row: 8, col: 3 } })];
      },
      "sheets[1].pivots[0].id",
      "duplicate-id",
    ],
    [
      "a source sheet that does not exist",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [
          range_pivot({
            source: {
              range: { sheet: "gone", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
            },
          }),
        ];
      },
      "sheets[0].pivots[0].source.range.sheet",
      "missing-reference",
    ],
    [
      "a field beyond the source width",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [range_pivot({ values: [{ field: 3, aggregation: "SUM" }] })];
      },
      "sheets[0].pivots[0]",
      "out-of-bounds",
    ],
    [
      "an anchor outside its sheet",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [range_pivot({ anchor: { row: 20, col: 0 } })];
      },
      "sheets[0].pivots[0].anchor",
      "out-of-bounds",
    ],
    [
      "an unknown aggregation",
      (input: WorkbookSnapshot) => {
        const pivot = range_pivot();
        Object.assign(pivot.values[0]!, { aggregation: "MEDIAN" });
        input.sheets[0]!.pivots = [pivot];
      },
      "sheets[0].pivots[0].values[0].aggregation",
      "invalid-value",
    ],
    [
      "a field on both rows and columns",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [range_pivot({ rows: [0], columns: [0] })];
      },
      "sheets[0].pivots[0].columns[0]",
      "invalid-value",
    ],
    [
      "an empty value number format",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [
          range_pivot({ values: [{ field: 1, aggregation: "SUM", numberFormat: "" }] }),
        ];
      },
      "sheets[0].pivots[0].values[0].numberFormat",
      "invalid-value",
    ],
    [
      "a value number format longer than a cell format",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [
          range_pivot({
            values: [{ field: 1, aggregation: "SUM", numberFormat: "0".repeat(256) }],
          }),
        ];
      },
      "sheets[0].pivots[0].values[0].numberFormat",
      "invalid-value",
    ],
    [
      "more filter values than the limit",
      (input: WorkbookSnapshot) => {
        input.sheets[0]!.pivots = [
          range_pivot({
            filters: [{ field: 0, only: Array.from({ length: 10_001 }, (_, index) => index) }],
          }),
        ];
      },
      "sheets[0].pivots[0].filters[0].only",
      "resource-limit",
    ],
    ...(
      [
        ["the older list of values", { field: 0, values: ["East"] }, ""],
        ["both lists at once", { field: 0, only: ["East"], allBut: ["West"] }, ""],
        ["no kept item", { field: 0, only: [] }, ""],
      ] as const
    ).map(
      ([name, filter, at]) =>
        [
          `a filter with ${name}`,
          (input: WorkbookSnapshot) => {
            input.sheets[0]!.pivots = [range_pivot({ filters: [filter as never] })];
          },
          `sheets[0].pivots[0].filters[0]${at}`,
          "invalid-value",
        ] as const,
    ),
  ])("rejects %s", (_name, mutate, path, code) => {
    const input = snapshot();
    mutate(input);
    const checked = validateWorkbookSnapshot(input);
    if (checked.ok) throw new Error("expected a rejection");
    expect(checked.errors).toContainEqual(expect.objectContaining({ path, code }));
  });
});

describe("pivot document operations", () => {
  it("keeps one undo entry per change and refuses references the workbook does not hold", () => {
    const grid = mount_grid([]);
    expect(grid.setPivot(range_pivot()).status).toBe("applied");
    expect(grid.setPivot(range_pivot({ name: "Renamed" })).status).toBe("applied");
    expect(only_pivot(grid, "p-range").name).toBe("Renamed");
    expect(grid.setPivot(range_pivot({ id: "p-second" })).status).not.toBe("applied");

    // The same ID on another sheet, a missing table and an out-of-range field change nothing.
    expect(grid.setPivot(range_pivot({ anchor: { row: 8, col: 3 } }), "data").status).not.toBe(
      "applied",
    );
    expect(grid.setPivot({ ...table_pivot(), source: { table: "t-gone" } }).status).not.toBe(
      "applied",
    );
    expect(
      grid.setPivot(range_pivot({ id: "p-wide", values: [{ field: 3, aggregation: "MAX" }] }))
        .status,
    ).not.toBe("applied");
    // Excel refuses a value field named like a source field, in any case.
    const clash = grid.setPivot({
      ...table_pivot(),
      values: [{ field: 2, aggregation: "SUM", name: "amount" }],
    });
    expect(clash.status).toBe("rejected");
    expect(clash.status === "rejected" ? clash.issues[0]?.message : "").toBe(
      "PivotTable field name already exists.",
    );
    expect(grid.getPivots().map((pivot) => pivot.id)).toEqual(["p-range"]);

    expect(grid.removePivot("p-range").status).toBe("applied");
    expect(grid.getPivots()).toEqual([]);
    grid.undo();
    expect(only_pivot(grid, "p-range").name).toBe("Renamed");
    grid.undo();
    expect(only_pivot(grid, "p-range")).toEqual(range_pivot());
    grid.undo();
    expect(grid.getPivots()).toEqual([]);
    grid.redo();
    expect(only_pivot(grid, "p-range")).toEqual(range_pivot());
  });

  it("checks anchor ownership in document-operation order", () => {
    const grid = mount_grid([]);
    grid.applyTransaction({
      patches: [
        { op: "setPivot", sheet: "report", pivot: range_pivot() },
        { op: "setPivot", sheet: "report", pivot: range_pivot({ id: "second" }) },
      ],
    });
    expect(grid.getPivots()).toEqual([]);
    expect(grid.setPivot(range_pivot()).status).toBe("applied");
    expect(
      grid.applyTransaction({
        patches: [
          { op: "removePivot", sheet: "report", id: "p-range" },
          { op: "setPivot", sheet: "report", pivot: range_pivot({ id: "second" }) },
        ],
      }).status,
    ).toBe("applied");
    expect(grid.getPivots().map((pivot) => pivot.id)).toEqual(["second"]);
  });
});

describe("pivot structural rewrites", () => {
  it.each([
    ["row", { op: "removeRows", sheet: "report", at: 1, count: 3 }, { row: 1, col: 1 }],
    ["last row", { op: "removeRows", sheet: "report", at: 2, count: 18 }, { row: 1, col: 1 }],
    ["column", { op: "removeColumns", sheet: "report", at: 0, count: 2 }, { row: 2, col: 0 }],
  ] as const)(
    "keeps the pivot when its anchor %s is deleted, and undo restores the exact definition",
    (_name, operation, anchor) => {
      const grid = mount_grid([range_pivot()]);
      expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied");
      expect(only_pivot(grid, "p-range")).toEqual(range_pivot({ anchor }));

      grid.undo();
      expect(only_pivot(grid, "p-range")).toEqual(range_pivot());
      grid.redo();
      expect(only_pivot(grid, "p-range")).toEqual(range_pivot({ anchor }));
    },
  );

  it.each<[string, DocumentOp, Pick<Range, "start" | "end">, Partial<PivotDefinition>]>([
    [
      "rows inserted above the source",
      { op: "addRows", sheet: "data", at: 0, count: 2 },
      { start: { row: 2, col: 0 }, end: { row: 7, col: 2 } },
      {},
    ],
    [
      "rows inserted inside the source",
      { op: "addRows", sheet: "data", at: 3, count: 1 },
      { start: { row: 0, col: 0 }, end: { row: 6, col: 2 } },
      {},
    ],
    [
      "a row deleted inside the source",
      { op: "removeRows", sheet: "data", at: 1, count: 2 },
      { start: { row: 0, col: 0 }, end: { row: 3, col: 2 } },
      {},
    ],
    [
      "a column inserted inside the source",
      {
        op: "addColumns",
        sheet: "data",
        at: 1,
        columns: [{ key: "new", header: "New", width: 80 }],
      },
      { start: { row: 0, col: 0 }, end: { row: 5, col: 3 } },
      { columns: [2], values: [{ field: 3, aggregation: "SUM", name: "Total" }] },
    ],
    [
      "a grouped column deleted from the source",
      { op: "removeColumns", sheet: "data", at: 1, count: 1 },
      { start: { row: 0, col: 0 }, end: { row: 5, col: 1 } },
      { columns: [], values: [{ field: 1, aggregation: "SUM", name: "Total" }] },
    ],
    [
      "columns moved within the source",
      { op: "moveColumns", sheet: "data", from: 0, count: 1, to: 2 },
      { start: { row: 0, col: 0 }, end: { row: 5, col: 2 } },
      {
        rows: [2],
        columns: [0],
        values: [{ field: 1, aggregation: "SUM", name: "Total" }],
        filters: [{ field: 2, only: ["East", 3, true, null] }],
        sort: [{ axis: "rows", field: 2, descending: true }],
      },
    ],
    [
      "the entire source moved down",
      { op: "moveRows", sheet: "data", from: 0, count: 6, to: 4 },
      { start: { row: 4, col: 0 }, end: { row: 9, col: 2 } },
      {},
    ],
  ])("rewrites the source for %s", (_name, operation, range, fields) => {
    const grid = mount_grid([range_pivot()]);
    expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied");
    expect(only_pivot(grid, "p-range")).toEqual(
      range_pivot({ source: { range: { sheet: "data", ...range } }, ...fields }),
    );
    grid.undo();
    expect(only_pivot(grid, "p-range")).toEqual(range_pivot());
  });

  it.each([
    ["every source row is deleted", { op: "removeRows", sheet: "data", at: 0, count: 6 }],
    ["the source sheet is removed", { op: "removeSheet", sheet: "data" }],
  ] as const)("marks a range source invalid when %s, and undo clears it", (_name, operation) => {
    const grid = mount_grid([range_pivot()]);
    expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied");
    // The reference stays verbatim, so the engine can show #REF! for it.
    expect(only_pivot(grid, "p-range").source).toEqual({ ...range_pivot().source, invalid: true });
    grid.undo();
    expect(only_pivot(grid, "p-range")).toEqual(range_pivot());
  });

  it("marks a table source invalid when the table is removed, and undo clears it", () => {
    const grid = mount_grid([table_pivot()]);
    expect(
      grid.applyTransaction({
        patches: [{ op: "removeTable", sheet: "data", tableId: "t-sales" }],
      }).status,
    ).toBe("applied");
    expect(only_pivot(grid, "p-table").source).toEqual({ table: "t-sales", invalid: true });
    grid.undo();
    expect(only_pivot(grid, "p-table")).toEqual(table_pivot());
  });

  describe("when somebody else's edit takes rows of its table", () => {
    const model_pivot = (): PivotDefinition => ({
      ...table_pivot(),
      source: { model: { table: "t-sales", fields: [{ table: "t-sales", column: "region" }] } },
      values: [{ measure: "m" }],
    });
    const measures = [{ id: "m", name: "Sold", table: "t-sales", formula: "=SUM(Sales[Amount])" }];
    const open = (pivot: PivotDefinition): Grid => {
      const base = snapshot([pivot]);
      const host = document.createElement("div");
      document.body.appendChild(host);
      const grid = gridFromSnapshot(host, {
        ...base,
        workbook: { ...base.workbook, dataModel: { relationships: [], measures } },
      });
      grids.push(grid);
      return grid;
    };
    const tables = (grid: Grid): WorkbookTable[] =>
      grid.store.getWorkbook().sheets.find(({ id }) => id === "data")?.tables ?? [];
    const open_again = (grid: Grid): WorkbookSnapshot => {
      const saved: WorkbookSnapshot = JSON.parse(JSON.stringify(grid.store.exportSnapshot?.()));
      const again = SheetwriteStore.fromSnapshot(saved);
      const exported = again.exportSnapshot();
      again.dispose?.();
      return exported;
    };
    const remove = (at: number, count: number): DocumentOp => ({
      op: "removeRows",
      sheet: "data",
      at,
      count,
    });
    /** Refused, because it isn't at the sheet's end. */
    const refused: DocumentOp = {
      op: "addColumns",
      sheet: "data",
      at: 1,
      atEnd: true,
      columns: [{ key: "refused", header: "refused", width: 80 }],
    };
    const header_alone = (): WorkbookTable => ({
      ...sales_table(),
      range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 0, col: 2 } },
    });
    const ways: [string, DocumentOp[], WorkbookTable[]][] = [
      ["all rows in one edit", [remove(1, 4)], [header_alone()]],
      ["all rows, one edit after the other", [remove(1, 2), remove(1, 2)], [header_alone()]],
      [
        "all rows by moving them away",
        [{ op: "moveRows", sheet: "data", from: 1, count: 4, to: 6 }],
        [header_alone()],
      ],
      ["the header, too", [remove(0, 5)], []],
      ["the header after all rows", [remove(1, 4), remove(0, 1)], []],
    ];
    const sources: [string, () => PivotDefinition][] = [
      ["a table", table_pivot],
      ["the data model", model_pivot],
    ];

    for (const [source_name, pivot] of sources) {
      it.each(ways)(
        `a pivot over ${source_name} keeps its source as long as the header is there: %s`,
        (_name, operations, left) => {
          const grid = open(pivot());
          for (const operation of operations) {
            expect(grid.applyRemoteOperations([operation]).status).toBe("applied");
          }

          const { source } = pivot();
          expect(tables(grid)).toEqual(left);
          expect(only_pivot(grid, "p-table").source).toEqual(
            left.length > 0 ? source : { ...source, invalid: true },
          );
          const again = open_again(grid);
          expect(again.sheets[0]?.pivots).toHaveLength(1);
          expect(again.sheets[1]?.tables ?? []).toEqual(left);
        },
      );

      it.each(ways)(
        `table and pivot over ${source_name} are back after a refused edit: %s`,
        (_name, operations) => {
          const grid = open(pivot());
          expect(grid.applyRemoteOperations([...operations, refused]).status).not.toBe("applied");

          expect(tables(grid)).toEqual([sales_table()]);
          expect(only_pivot(grid, "p-table")).toEqual(pivot());
        },
      );
    }
  });

  it("gets its table back by an undo when it stands below it on the same sheet", () => {
    const below: PivotDefinition = { ...table_pivot(), anchor: { row: 7, col: 0 } };
    const grid = mount_grid([]);
    expect(
      grid.applyTransaction({ patches: [{ op: "setPivot", sheet: "data", pivot: below }] }).status,
    ).toBe("applied");
    const removed: DocumentOp = { op: "removeRows", sheet: "data", at: 0, count: 5 };
    expect(grid.applyTransaction({ patches: [removed] }).status).toBe("applied");
    expect(only_pivot(grid, "p-table")).toEqual({
      ...below,
      anchor: { row: 2, col: 0 },
      source: { table: "t-sales", invalid: true },
    });

    grid.undo();
    expect(only_pivot(grid, "p-table")).toEqual(below);
    expect(grid.store.getWorkbook().sheets[1]?.tables).toEqual([sales_table()]);
  });

  it("moves a recorded undo with the pivot when a peer inserts rows above it", () => {
    const grid = mount_grid([]);
    grid.setPivot(range_pivot());
    grid.setPivot(range_pivot({ name: "Renamed" }));
    grid.applyRemoteOperations([{ op: "addRows", sheet: "report", at: 0, count: 4 }]);
    expect(only_pivot(grid, "p-range").anchor).toEqual({ row: 6, col: 1 });

    // The undo was recorded with the anchor at row 2; it must follow the insert.
    grid.undo();
    expect(only_pivot(grid, "p-range")).toEqual(range_pivot({ anchor: { row: 6, col: 1 } }));
  });

  it.each([
    ["rows", { op: "removeRows", sheet: "report", at: 2, count: 18 }],
    ["columns", { op: "removeColumns", sheet: "report", at: 1, count: 5 }],
  ] as const)(
    "restores an older pivot undo after the trailing %s holding its anchor are deleted and restored",
    (_name, operation) => {
      const grid = mount_grid([]);
      grid.setPivot(range_pivot());
      grid.setPivot(range_pivot({ name: "Renamed" }));
      expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied");

      grid.undo();
      const report = grid.store.getWorkbook().sheets.find((sheet) => sheet.id === "report");
      expect([report?.rowCount, report?.columns.length]).toEqual([20, 6]);
      expect(only_pivot(grid, "p-range").name).toBe("Renamed");

      grid.undo();
      expect(only_pivot(grid, "p-range")).toEqual(range_pivot());
    },
  );

  it.each<[string, DocumentOp[], { row: number; col: number }]>([
    ["rows", [{ op: "removeRows", sheet: "report", at: 2, count: 18 }], { row: 1, col: 1 }],
    ["columns", [{ op: "removeColumns", sheet: "report", at: 1, count: 5 }], { row: 2, col: 0 }],
    [
      // The fallback must use the row count right after the delete, not after the batch.
      "rows and then re-adds some",
      [
        { op: "removeRows", sheet: "report", at: 2, count: 18 },
        { op: "addRows", sheet: "report", at: 2, count: 5 },
      ],
      { row: 1, col: 1 },
    ],
  ])(
    "keeps an older pivot undo applicable after a peer deletes the trailing %s holding its anchor",
    (_name, operations, anchor) => {
      const grid = mount_grid([]);
      grid.setPivot(range_pivot());
      grid.setPivot(range_pivot({ name: "Renamed" }));
      expect(grid.applyRemoteOperations(operations).status).toBe("applied");

      // The recorded anchor fell back inside the shrunken sheet, so the undo still applies.
      grid.undo();
      expect(only_pivot(grid, "p-range")).toEqual(range_pivot({ anchor }));
    },
  );
});

describe("pivot collaboration", () => {
  it("rebases a pending pivot past a remote insert and conflicts on the same pivot ID", () => {
    const local: DocumentOp[] = [{ op: "setPivot", sheet: "report", pivot: range_pivot() }];

    const shifted = rebaseDocumentOperations(local, [
      { op: "addRows", sheet: "report", at: 0, count: 3 },
      { op: "addRows", sheet: "data", at: 0, count: 1 },
    ]);
    if (shifted.status !== "rebased") throw new Error("expected a rebase");
    expect(shifted.operations).toEqual([
      {
        op: "setPivot",
        sheet: "report",
        pivot: range_pivot({
          anchor: { row: 5, col: 1 },
          source: { range: { sheet: "data", start: { row: 1, col: 0 }, end: { row: 6, col: 2 } } },
        }),
      },
    ]);

    expect(
      rebaseDocumentOperations(local, [{ op: "removePivot", sheet: "report", id: "p-range" }]),
    ).toMatchObject({ status: "conflict", conflict: { code: "overlapping-edit" } });
    expect(rebaseDocumentOperations(local, [{ op: "removeSheet", sheet: "data" }])).toMatchObject({
      status: "conflict",
      conflict: { code: "sheet-removed" },
    });
  });

  it("delivers a pivot change to a synced peer", async () => {
    const base = { ...snapshot([]), documentId: "pivot-doc", version: 0 };
    const adapter = new MemoryPersistenceAdapter(base);
    const hosts = [document.createElement("div"), document.createElement("div")];
    document.body.append(...hosts);
    const sender = gridFromSnapshot(hosts[0]!, structuredClone(base));
    const peer = gridFromSnapshot(hosts[1]!, structuredClone(base));
    grids.push(sender, peer);
    const options = { documentId: "pivot-doc", serverVersion: 0 };
    const sender_sync = new SyncCoordinator(sender, adapter, options);
    const peer_sync = new SyncCoordinator(peer, adapter, options);
    try {
      const pivot = range_pivot();
      expect(
        sender.applyTransaction({ patches: [{ op: "setPivot", sheet: "report", pivot }] }).status,
      ).toBe("applied");
      expect(await sender_sync.sendNext()).toMatchObject({ status: "applied", version: 1 });

      const tail = await adapter.commit({
        documentId: "pivot-doc",
        baseVersion: 0,
        clientMutationId: "read-tail",
        operations: [],
      });
      if (tail.status !== "conflict" || !tail.operationsSinceBase) {
        throw new Error("the adapter must return the committed version");
      }
      for (const version of tail.operationsSinceBase) {
        await peer_sync.applyVersionedOperation(version);
      }
      expect(peer.getPivots()).toEqual([pivot]);
      expect(peer.getPivotResult("report", pivot.id)).toEqual(
        sender.getPivotResult("report", pivot.id),
      );
    } finally {
      sender_sync.destroy();
      peer_sync.destroy();
    }
  });
});

describe("pivot engine boundary", () => {
  it("validates saved scalar counts, resource limits and sheet bounds", () => {
    for (const [saved_output, path, code] of [
      [{ rows: 2, cols: 2, cells: [1] }, "cells", "invalid-value"],
      [{ rows: 1_000_001, cols: 1, cells: [] }, "", "resource-limit"],
      [{ rows: 1, cols: 1, cells: [Infinity] }, "cells[0]", "non-serializable"],
      [{ rows: 20, cols: 1, cells: Array.from({ length: 20 }, () => 1) }, "", "out-of-bounds"],
    ] as const) {
      const checked = validateWorkbookSnapshot(
        snapshot([
          range_pivot({
            savedOutput: { ...saved_output, cells: [...saved_output.cells] },
          }),
        ]),
      );
      if (checked.ok) throw new Error("expected invalid saved output");
      expect(checked.errors).toContainEqual(
        expect.objectContaining({
          path: `sheets[0].pivots[0].savedOutput${path ? `.${path}` : ""}`,
          code,
        }),
      );
    }
    expect(
      validateWorkbookSnapshot(
        snapshot([
          range_pivot({
            savedOutput: { rows: 2, cols: 2, cells: ["Excel", null, true, 30] },
          }),
        ]),
      ).ok,
    ).toBe(true);
  });

  it("keeps definitions and output across engine memory release", async () => {
    const store = new SheetwriteStore(structuredClone(workbook([range_pivot()])));
    try {
      const before = store.exportSnapshot();
      const result = store.getPivotResult("report", "p-range");
      await releaseEngineMemory();
      expect(store.exportSnapshot()).toEqual(before);
      expect(store.getPivots("report")).toEqual([range_pivot()]);
      expect(store.getPivotResult("report", "p-range")).toEqual(result);
      expect(store.getPivotResult("report", "p-missing")).toBeNull();

      // The store still accepts changes after the release.
      expect(store.removePivot("p-range").status).toBe("applied");
      expect(store.getPivots()).toEqual([]);
    } finally {
      store.dispose();
    }
  });

  it("keeps a saved output in the document without showing it", () => {
    const pivot = range_pivot({ savedOutput: { rows: 1, cols: 1, cells: [999] } });
    const store = new SheetwriteStore(structuredClone(workbook([pivot])));
    try {
      expect(store.getPivotResult("report", pivot.id)?.cells).not.toContain(999);
      expect(store.getPivots("report")[0]?.savedOutput).toEqual(pivot.savedOutput);
      expect(store.setPivot(pivot).status).toBe("applied");
      expect(store.getPivots("report")[0]?.savedOutput).toBeUndefined();
    } finally {
      store.dispose();
    }
  });

  it("accepts a write into a pivot's output when an earlier patch in the batch removes it", () => {
    const pivot = range_pivot();
    const store = new SheetwriteStore(structuredClone(workbook([pivot])));
    const addr = { sheet: "report", row: 3, col: 2 };
    try {
      const outcome = store.applyTransaction({
        patches: [
          { op: "removePivot", sheet: "report", id: pivot.id },
          { op: "set", addr, value: { kind: "literal", value: 7 } },
        ],
      });

      expect(outcome.status === "applied" && outcome.transaction.patches.length).toBe(2);
      expect(store.getCell(addr).resolved).toBe(7);
    } finally {
      store.dispose();
    }
  });
});
