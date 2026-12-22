import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { filterScopeAt, withTableFilterButtons } from "../src/store/autofilter.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type {
  CellScalar,
  ColumnFilter,
  FilterCondition,
  Range,
  WorkbookSnapshot,
  WorkbookTable,
} from "../src/types.js";

let restore_stubs: () => void;
const disposers: (() => void)[] = [];

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(() => {
  for (const dispose of disposers.splice(0).reverse()) dispose();
  restore_stubs();
  document.body.replaceChildren();
});

const ROWS: (readonly CellScalar[])[] = [
  ["Title", null],
  ["Item", "Qty"],
  ["apple", 3],
  ["Apricot", 12],
  ["banana", 7],
  ["fig", null],
  ["grape", 20],
  ["Total", 42],
];

/**
 * By default a title row, then A2:B7 with a header and five items, then a
 * total row below.
 */
function snapshot(
  rows: readonly (readonly CellScalar[])[] = ROWS,
  tables?: WorkbookTable[],
): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Orders",
        order: 0,
        rowCount: rows.length,
        columns: (rows[0] ?? []).map((_value, col) => ({
          key: `c${col}`,
          header: String.fromCharCode(65 + col),
          width: 80,
          type: rows.some((row) => typeof row[col] === "number") ? "number" : "text",
        })),
        ...(tables ? { tables } : {}),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: rows.length,
            colCount: rows[0]?.length ?? 0,
            cells: rows.flatMap((row, row_offset) =>
              row.flatMap((value, col_offset) =>
                value === null
                  ? []
                  : [
                      {
                        rowOffset: row_offset,
                        colOffset: col_offset,
                        value: { kind: "literal" as const, value },
                      },
                    ],
              ),
            ),
          },
        ],
      },
    ],
  };
}

const RANGE: Range = { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 6, col: 1 } };

function mount(source: WorkbookSnapshot = snapshot()): { grid: GridImpl; store: SheetwriteStore } {
  const store = SheetwriteStore.fromSnapshot(source);
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 640, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 320, configurable: true });
  document.body.appendChild(host);
  const grid = new GridImpl(host, { workbook: store.getWorkbook() }, store);
  disposers.push(
    () => store.dispose(),
    () => grid.destroy(),
  );
  return { grid, store };
}

/** The first-column text of every shown row, top to bottom. */
function shown(store: SheetwriteStore): CellScalar[] {
  return Array.from({ length: store.viewRowCount("s1") }, (_unused, view_row) => {
    const row = store.dataRowAt("s1", view_row);
    return store.getCell({ sheet: "s1", row, col: 0 }).resolved;
  });
}

const custom = (
  join: "and" | "or",
  ...conditions: [FilterCondition] | [FilterCondition, FilterCondition]
): ColumnFilter => ({ kind: "custom", join, conditions });

describe("AutoFilter", () => {
  it("filters only the range's rows below its header", () => {
    const { grid, store } = mount();
    expect(grid.setAutoFilter(RANGE).status).toBe("applied");
    grid.setColumnFilter(1, { kind: "compare", op: "gt", value: 5 });

    // The title above, the header and the total row below always show.
    expect(shown(store)).toEqual(["Title", "Item", "Apricot", "banana", "grape", "Total"]);
    expect(grid.getAutoFilter()).toEqual({ range: RANGE });
  });

  it("filters with Excel's custom conditions", () => {
    const { grid, store } = mount();
    grid.setAutoFilter(RANGE);
    const items = (filter: ColumnFilter) => {
      grid.setColumnFilter(0, filter);
      return shown(store).slice(2, -1);
    };

    expect(items(custom("and", { op: "beginsWith", value: "a" }))).toEqual(["apple", "Apricot"]);
    expect(items(custom("and", { op: "endsWith", value: "e" }))).toEqual(["apple", "grape"]);
    expect(items(custom("and", { op: "contains", value: "an" }))).toEqual(["banana"]);
    expect(items(custom("and", { op: "notContains", value: "p" }))).toEqual(["banana", "fig"]);
    expect(items(custom("or", { op: "eq", value: "fig" }, { op: "eq", value: "GRAPE" }))).toEqual([
      "fig",
      "grape",
    ]);
    grid.setColumnFilter(0, null);
    grid.setColumnFilter(1, custom("and", { op: "gte", value: 5 }, { op: "lt", value: 20 }));
    expect(shown(store).slice(2, -1)).toEqual(["Apricot", "banana"]);
  });

  it("turns on and off as one undo step each, clearing the filters", () => {
    const { grid, store } = mount();
    grid.setAutoFilter(RANGE);
    grid.setColumnFilter(1, { kind: "empty" });
    expect(shown(store)).toEqual(["Title", "Item", "fig", "Total"]);

    grid.setAutoFilter(null);
    expect(grid.getAutoFilter()).toBeNull();
    expect(grid.getColumnFilters().size).toBe(0);
    expect(shown(store)).toHaveLength(ROWS.length);

    grid.undo();
    expect(grid.getAutoFilter()).toEqual({ range: RANGE });
    expect(shown(store)).toEqual(["Title", "Item", "fig", "Total"]);
    grid.redo();
    expect(grid.getAutoFilter()).toBeNull();
  });

  it("filters again only on Reapply, as Excel does", () => {
    const { grid, store } = mount();
    grid.setAutoFilter(RANGE);
    grid.setColumnFilter(1, { kind: "compare", op: "gt", value: 5 });
    grid.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 4, col: 1 }, value: { kind: "literal", value: 1 } },
      ],
    });
    expect(shown(store)).toContain("banana");

    expect(grid.reapplyFilter().status).toBe("applied");
    expect(shown(store)).not.toContain("banana");
  });

  it("keeps the shown rows through row edits and their undo, as Excel does", () => {
    const { grid, store } = mount();
    grid.setAutoFilter(RANGE);
    grid.setColumnFilter(1, { kind: "compare", op: "gt", value: 5 });
    grid.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 4, col: 1 }, value: { kind: "literal", value: 1 } },
      ],
    });

    // Banana no longer matches, but only Reapply may hide it. A new row shows.
    grid.insertRows(4);
    const with_new_row = ["Title", "Item", "Apricot", null, "banana", "grape", "Total"];
    expect(shown(store)).toEqual(with_new_row);

    // The changed row itself comes back visible, as in Excel.
    grid.removeRows(5);
    grid.undo();
    expect(shown(store)).toEqual(with_new_row);

    // Of apple and Apricot, undo brings back only the one that was shown.
    grid.removeRows(2, 2);
    expect(shown(store)).toEqual(["Title", "Item", null, "banana", "grape", "Total"]);
    grid.undo();
    expect(shown(store)).toEqual(with_new_row);

    store.hideRows("s1", [3]);
    expect(shown(store)).toEqual(["Title", "Item", null, "banana", "grape", "Total"]);
    store.showRows("s1", [3]);
    expect(shown(store)).toEqual(with_new_row);

    // Rows that a sheet grows by at its end go through a path of their own.
    grid.applyTransaction({
      patches: [{ op: "addRows", sheet: "s1", at: 9, count: 2, atEnd: true }],
    });
    expect(shown(store)).toEqual([...with_new_row, null, null]);
    grid.undo();
    expect(shown(store)).toEqual(with_new_row);

    grid.reapplyFilter();
    expect(shown(store)).toEqual(["Title", "Item", "Apricot", "grape", "Total"]);
  });

  it("keeps the shown rows through column edits and their undo", () => {
    const { grid, store } = mount(snapshot(ROWS.map((row) => [...row, null])));
    grid.setAutoFilter({ ...RANGE, end: { row: 6, col: 2 } });
    grid.setColumnFilter(1, { kind: "compare", op: "gt", value: 5 });
    grid.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 4, col: 1 }, value: { kind: "literal", value: 1 } },
      ],
    });
    const before = ["Title", "Item", "Apricot", "banana", "grape", "Total"];

    // A column that isn't filtered.
    grid.removeColumns(2);
    expect(shown(store)).toEqual(before);
    grid.undo();
    expect(shown(store)).toEqual(before);

    // The filter moves with its column before a row goes and comes back.
    grid.insertColumns(1);
    grid.removeRows(6);
    grid.undo();
    expect(shown(store)).toEqual(before);
    grid.undo();
    expect(shown(store)).toEqual(before);
  });

  it("keeps the order of a sorted view through row edits and their undo", () => {
    const { grid, store } = mount(
      snapshot([
        ["one", 1],
        ["four", 4],
        ["three", 3],
        ["two", 2],
      ]),
    );
    grid.setViewSort([{ col: 1, ascending: false }]);
    grid.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 2, col: 1 }, value: { kind: "literal", value: 9 } },
      ],
    });
    expect(shown(store)).toEqual(["four", "three", "two", "one"]);

    // A new row shows directly above the one it was inserted before.
    grid.insertRows(3);
    expect(shown(store)).toEqual(["four", "three", null, "two", "one"]);

    grid.removeRows(0);
    expect(shown(store)).toEqual(["four", "three", null, "two"]);
    grid.undo();
    expect(shown(store)).toEqual(["four", "three", null, "two", "one"]);

    // Now "three" has the highest value, but undo puts it back in its place.
    grid.removeRows(2);
    grid.undo();
    expect(shown(store)).toEqual(["four", "three", null, "two", "one"]);

    // The same keys again sort by the values as they are now.
    grid.setViewSort([{ col: 1, ascending: false }]);
    expect(shown(store)).toEqual(["three", "four", "two", "one", null]);
  });

  it("sorts and filters a restored row again after someone else's edit", () => {
    const { grid, store } = mount(
      snapshot([
        ["four", 4],
        ["two and a half", null],
        ["three", 3],
        ["two", 2],
      ]),
    );
    const remote_row = () =>
      grid.applyRemoteOperations([{ op: "addRows", sheet: "s1", at: 0, count: 1 }]);
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 1, col: 1 },
          value: { kind: "formula", src: "=B1-1.5" },
        },
      ],
    });

    grid.setViewSort([{ col: 1, ascending: false }]);
    grid.removeRows(1);
    remote_row();
    grid.undo();
    expect(shown(store)).toEqual([null, "four", "three", "two and a half", "two"]);

    grid.setViewSort([]);
    grid.setColumnFilter(1, { kind: "compare", op: "gt", value: 2.2 });
    grid.removeRows(2);
    remote_row();
    grid.undo();
    expect(shown(store)).toEqual([null, "four", "two and a half", "three"]);
  });

  describe("undo of a removed row after someone else's row edit", () => {
    const over_five = (rows: (readonly CellScalar[])[]) => {
      const { grid, store } = mount(snapshot(rows));
      grid.setColumnFilter(1, { kind: "compare", op: "gt", value: 5 });

      return { grid, store };
    };

    it("shows a row that matches, though they removed a hidden one at the same place", () => {
      const { grid, store } = over_five([
        ["low", 1],
        ["mine", 11],
        ["high", 12],
      ]);

      grid.removeRows(1);
      grid.applyRemoteOperations([{ op: "removeRows", sheet: "s1", at: 0, count: 1 }]);
      grid.undo();
      expect(shown(store)).toEqual(["mine", "high"]);
    });

    it("hides a row that doesn't match, though they removed a shown one at the same place", () => {
      const { grid, store } = over_five([
        ["mine", 1],
        ["theirs", 11],
        ["high", 12],
      ]);

      grid.removeRows(0);
      grid.applyRemoteOperations([{ op: "removeRows", sheet: "s1", at: 0, count: 1 }]);
      grid.undo();
      expect(shown(store)).toEqual(["high"]);
    });

    it("doesn't take an earlier removal for the one it undoes, once they added a row", () => {
      const { grid, store } = over_five([
        ["top", 10],
        ["last removed", 11],
        ["first removed", 1],
        ["high", 12],
      ]);

      grid.removeRows(2);
      grid.removeRows(1);
      grid.applyRemoteOperations([{ op: "addRows", sheet: "s1", at: 0, count: 1 }]);
      grid.undo();
      expect(shown(store)).toEqual([null, "top", "last removed", "high"]);
    });

    it("leaves rows alone that their undo brings back", () => {
      const { grid, store } = over_five([
        ["mine", 1],
        ["high", 12],
      ]);

      grid.removeRows(0);
      grid.applyRemoteOperations([{ op: "addRows", sheet: "s1", at: 0, count: 1 }], {
        commitReason: "undo",
      });
      expect(shown(store)).toEqual([null, "high"]);

      grid.undo();
      expect(shown(store)).toEqual([null, "high"]);
    });
  });

  it("moves with inserted rows and columns, and goes with its header row", () => {
    const { grid } = mount();
    grid.setAutoFilter(RANGE);
    grid.setColumnFilter(1, { kind: "nonEmpty" });

    grid.insertRows(0, 2);
    grid.insertColumns(0);
    expect(grid.getAutoFilter()?.range).toEqual({
      sheet: "s1",
      start: { row: 3, col: 1 },
      end: { row: 8, col: 2 },
    });
    expect([...grid.getColumnFilters().keys()]).toEqual([2]);

    grid.removeRows(3);
    expect(grid.getAutoFilter()).toBeNull();
    grid.undo();
    expect(grid.getAutoFilter()?.range.start).toEqual({ row: 3, col: 1 });
    expect([...grid.getColumnFilters().keys()]).toEqual([2]);
  });

  it("saves with the snapshot and rejects a range outside its sheet", () => {
    const { grid, store } = mount();
    grid.setAutoFilter(RANGE);
    grid.setColumnFilter(0, custom("and", { op: "beginsWith", value: "a" }));

    const saved = store.exportSnapshot();
    const reloaded = SheetwriteStore.fromSnapshot(saved);
    disposers.push(() => reloaded.dispose());
    expect(reloaded.exportSnapshot().sheets[0]?.autoFilter).toEqual({ range: RANGE });
    expect(shown(reloaded)).toEqual(["Title", "Item", "apple", "Apricot", "Total"]);

    const outside = structuredClone(saved);
    outside.sheets[0]!.autoFilter = { range: { ...RANGE, end: { row: 99, col: 1 } } };
    expect(validateWorkbookSnapshot(outside).ok).toBe(false);
    // A range given bottom-up would repeat rows in the view; it is refused.
    const reversed = structuredClone(saved);
    reversed.sheets[0]!.autoFilter = {
      range: { sheet: "s1", start: { row: 6, col: 1 }, end: { row: 1, col: 0 } },
    };
    expect(validateWorkbookSnapshot(reversed).ok).toBe(false);
    const bad_condition = structuredClone(saved);
    bad_condition.sheets[0]!.filters = [
      [0, { kind: "custom", join: "and", conditions: [{ op: "contains", value: 3 }] }],
    ];
    expect(validateWorkbookSnapshot(bad_condition).ok).toBe(false);
  });

  it("matches a case-insensitive contains filter's non-ASCII text when several filters apply", () => {
    const { grid, store } = mount();
    grid.setAutoFilter(RANGE);
    const item = (row: number, value: string) => ({
      op: "set" as const,
      addr: { sheet: "s1", row, col: 0 },
      value: { kind: "literal" as const, value },
    });
    grid.applyTransaction({ patches: [item(2, "École"), item(3, "école")] });

    // A second filter sends both through the engine's multi-filter scan.
    grid.setColumnFilter(0, { kind: "contains", text: "É" });
    grid.setColumnFilter(1, { kind: "nonEmpty" });

    // Excel ignores case for every letter, so both spellings match.
    expect(shown(store)).toEqual(["Title", "Item", "École", "école", "Total"]);
  });
});

const FILTER_BUTTONS = { name: "autoFilter", attributes: {}, text: "", children: [] };

/** Table1 on A2:B8 of the default rows: a header, five items and a totals row. */
const TABLE: WorkbookTable = {
  id: "t1",
  name: "Table1",
  range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 7, col: 1 } },
  columns: [
    { id: "c1", name: "Item" },
    { id: "c2", name: "Qty" },
  ],
  headerRow: true,
  totalsRow: true,
  autoFilter: FILTER_BUTTONS,
};

/** Set the filter of the table's column `index` as one transaction. */
function filter_table(grid: GridImpl, table: WorkbookTable, index: number, filter: ColumnFilter) {
  const current = grid.store.getWorkbook().sheets[0]?.tables?.find(({ id }) => id === table.id);
  if (!current) throw new Error(`no table ${table.id}`);
  const columns = current.columns.map((column, at) =>
    at === index ? { ...column, filter } : column,
  );
  return grid.applyTransaction({
    patches: [{ op: "updateTable", sheet: "s1", tableId: table.id, patch: { columns } }],
  });
}

describe("table AutoFilter", () => {
  it("filters the table's data rows, keeps through undo and snapshots, and goes with its buttons", () => {
    const { grid, store } = mount(snapshot(ROWS, [TABLE]));
    expect(filter_table(grid, TABLE, 1, { kind: "compare", op: "gt", value: 5 }).status).toBe(
      "applied",
    );

    // The title above, the header and the totals row always show.
    const filtered = ["Title", "Item", "Apricot", "banana", "grape", "Total"];
    expect(shown(store)).toEqual(filtered);
    // The worksheet has no AutoFilter of its own.
    expect(grid.getAutoFilter()).toBeNull();
    expect(grid.getColumnFilters().size).toBe(0);

    grid.undo();
    expect(shown(store)).toHaveLength(ROWS.length);
    grid.redo();
    expect(shown(store)).toEqual(filtered);

    const reloaded = SheetwriteStore.fromSnapshot(store.exportSnapshot());
    disposers.push(() => reloaded.dispose());
    expect(shown(reloaded)).toEqual(filtered);

    // Verified in Excel 16.0.20625: Filter Button off hides the buttons and
    // keeps the filter; on again shows them with the filter.
    const buttons = (shown_buttons: boolean) =>
      grid.applyTransaction({
        patches: [
          {
            op: "updateTable",
            sheet: "s1",
            tableId: "t1",
            patch: { autoFilter: withTableFilterButtons(FILTER_BUTTONS, 2, shown_buttons) },
          },
        ],
      });
    expect(buttons(false).status).toBe("applied");
    expect(shown(store)).toEqual(filtered);
    expect(filterScopeAt(store.getWorkbook().sheets[0]!, 1, 1)).toBeUndefined();
    buttons(true);
    expect(shown(store)).toEqual(filtered);
    expect(filterScopeAt(store.getWorkbook().sheets[0]!, 1, 1)?.table?.id).toBe("t1");

    // Removing the AutoFilter removes its filters, as Data › Filter does.
    grid.applyTransaction({
      patches: [{ op: "updateTable", sheet: "s1", tableId: "t1", patch: { autoFilter: null } }],
    });
    expect(shown(store)).toHaveLength(ROWS.length);
    expect(store.getWorkbook().sheets[0]?.tables?.[0]?.columns[1]?.filter).toBeUndefined();
  });

  it("filters beside the sheet AutoFilter: a row either one hides is hidden", () => {
    const rows: (readonly CellScalar[])[] = [
      ["Item", "Qty", null, "Code"],
      ["apple", 3, null, "x"],
      ["fig", 9, null, "y"],
      ["grape", 20, null, "x"],
    ];
    const table: WorkbookTable = {
      ...TABLE,
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
      totalsRow: false,
    };
    const { grid, store } = mount(snapshot(rows, [table]));
    const code: Range = { sheet: "s1", start: { row: 0, col: 3 }, end: { row: 3, col: 3 } };
    expect(grid.setAutoFilter(code).status).toBe("applied");
    grid.setColumnFilter(3, { kind: "values", values: ["x"] });
    filter_table(grid, table, 1, { kind: "compare", op: "gt", value: 5 });

    expect(shown(store)).toEqual(["Item", "grape"]);
    expect([...grid.getColumnFilters().keys()]).toEqual([3]);
  });

  it("refuses a sheet AutoFilter over a table, and Data › Filter in a table toggles the table's", async () => {
    const { grid, store } = mount(snapshot(ROWS, [TABLE]));
    expect(grid.setAutoFilter(RANGE).status).toBe("rejected");

    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 3, col: 1 } });
    grid.actions.toggleAutoFilter();
    const table = () => store.getWorkbook().sheets[0]?.tables?.[0];
    expect(table()?.autoFilter).toBeUndefined();
    expect(grid.getAutoFilter()).toBeNull();
    grid.actions.toggleAutoFilter();
    expect(table()?.autoFilter).toBeDefined();

    // Verified in Excel 16.0.20625: over the table and cells beside it, Data ›
    // Filter is greyed out and does nothing.
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 7, col: 3 } },
    });
    expect(grid.getCommandState("filter").disabled).toBe(true);
    grid.actions.toggleAutoFilter();
    expect([table()?.autoFilter !== undefined, grid.getAutoFilter()]).toEqual([true, null]);

    // In a table without a header row, it brings the header row back with its buttons.
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 1, col: 0 },
          value: { kind: "literal", value: null },
        },
        {
          op: "set",
          addr: { sheet: "s1", row: 1, col: 1 },
          value: { kind: "literal", value: null },
        },
        {
          op: "updateTable",
          sheet: "s1",
          tableId: "t1",
          patch: {
            headerRow: false,
            autoFilter: null,
            range: { sheet: "s1", start: { row: 2, col: 0 }, end: { row: 7, col: 1 } },
          },
        },
      ],
    });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 3, col: 1 } });
    // The command's code loads first; the header row's change marks the end.
    const changed = Promise.withResolvers<void>();
    const stop = store.on("change", () => changed.resolve());
    grid.actions.toggleAutoFilter();
    await changed.promise;
    stop();
    expect([table()?.headerRow, table()?.autoFilter !== undefined]).toEqual([true, true]);
  });
});
