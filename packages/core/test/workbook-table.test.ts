import { beforeAll, describe, expect, it } from "bun:test";

import {
  type Column,
  type DocumentOp,
  initSheetwrite,
  SheetwriteStore,
  validateWorkbookSnapshot,
  validateWorkbookTableName,
  type Workbook,
  type WorkbookSnapshot,
  type WorkbookTable,
  type WorkbookTableXmlElement,
} from "../src/index.js";
import { rebaseDocumentOperations } from "../src/sync-entry.js";

/** A table-rule XML element, as XLSX import keeps it. */
const xml = (
  name: string,
  attributes: Record<string, string> = {},
  children: WorkbookTableXmlElement[] = [],
  text = "",
): WorkbookTableXmlElement => ({ name, attributes, text, children });

const columns = (count: number): Column[] =>
  Array.from({ length: count }, (_, index) => ({
    key: `column-${index}`,
    header: `Column ${index}`,
    width: 100,
  }));

const table = (name = "Sales"): WorkbookTable => ({
  id: "table-sales",
  name,
  range: {
    sheet: "data",
    start: { row: 0, col: 0 },
    end: { row: 3, col: 1 },
  },
  columns: [
    { id: "amount-id", name: "Amount" },
    { id: "quantity-id", name: "Quantity" },
  ],
  headerRow: true,
  totalsRow: false,
  style: { name: "TableStyleMedium2", showRowStripes: true },
});

const workbook = (tables: WorkbookTable[] = []): Workbook => ({
  activeSheet: "data",
  sheets: [
    {
      id: "data",
      name: "Data",
      rowCount: 8,
      columns: columns(3),
      ...(tables.length > 0 ? { tables } : {}),
    },
    { id: "summary", name: "Summary", rowCount: 4, columns: columns(2) },
  ],
});

const snapshot = (tables: WorkbookTable[] = []): WorkbookSnapshot => ({
  schemaVersion: 2,
  workbook: { activeSheet: "data" },
  sheets: workbook(tables).sheets.map((sheet, order) => ({
    id: sheet.id,
    name: sheet.name,
    order,
    rowCount: sheet.rowCount,
    columns: sheet.columns,
    ...(sheet.tables ? { tables: sheet.tables } : {}),
    cells: [],
  })),
});

beforeAll(async () => {
  await initSheetwrite();
});

describe("canonical workbook tables", () => {
  it("rejects case-insensitive table/defined-name collisions in both creation orders", () => {
    const named_first = workbook();
    named_first.namedRanges = [
      {
        name: "sales",
        range: { sheet: "data", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
      },
    ];
    const first_store = new SheetwriteStore(named_first);
    expect(
      first_store.applyTransaction({ patches: [{ op: "addTable", table: table("Sales") }] }).status,
    ).not.toBe("applied");
    first_store.dispose();

    const second_store = new SheetwriteStore(workbook([table("CAFÉ")]));
    expect(
      second_store.applyTransaction({
        patches: [
          {
            op: "setNamedRange",
            namedRange: {
              name: "café",
              range: { sheet: "data", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
            },
          },
        ],
      }).status,
    ).not.toBe("applied");
    second_store.dispose();
  });

  // Recorded in Excel 16.0 (build 20625), which changes none of them.
  it("takes a name in any script as it was typed", () => {
    for (const name of [
      "ទំនិញ",
      "ខ្មែរ",
      "ក១២",
      "ราคา",
      "ที่",
      "मूल्य",
      "क\u094D\u200Dष",
      "سِعْر",
      "gia\u0301",
      "gi\u00E1",
      "Doanh_thu",
      "😀",
      "a€b",
      "\u0E35a",
      "→",
      "½",
    ]) {
      expect(validateWorkbookTableName(name)).toEqual({ ok: true, name });
      const saved = snapshot([table(name)]);
      saved.workbook.namedRanges = [{ name: `${name}_2`, formula: "=5" }];
      expect(validateWorkbookSnapshot(saved).ok).toBe(true);
    }
    for (const name of ["ំក", "១a", "\u0301a", "\u200Da", "€", "a b"]) {
      expect(validateWorkbookTableName(name)).toEqual({ ok: false, code: "invalid-characters" });
    }
  });

  it("rejects namespace-conflicting snapshots before allocation", () => {
    const duplicate_column_ids = snapshot([table()]);
    duplicate_column_ids.sheets[0]!.tables![0]!.columns[1]!.id = "amount-id";
    expect(validateWorkbookSnapshot(duplicate_column_ids).ok).toBe(false);

    const collision = snapshot([table("Sales")]);
    collision.workbook.namedRanges = [
      {
        name: "sales",
        range: { sheet: "data", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
      },
    ];
    const checked = validateWorkbookSnapshot(collision);
    expect(checked.ok).toBe(false);
    if (checked.ok) throw new Error("expected collision rejection");
    expect(checked.errors).toContainEqual(
      expect.objectContaining({ path: "workbook.namedRanges[0].name", code: "duplicate-id" }),
    );
  });

  it("refuses a table with a taken id or a reversed range, and keeps the others", () => {
    const reversed = { sheet: "summary", start: { row: 3, col: 1 }, end: { row: 0, col: 0 } };
    const on = (sheet: string): WorkbookTable => ({
      ...table("Other"),
      range: { sheet, start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
    });
    const store = new SheetwriteStore(workbook([table()]));
    const added_sheet = { ...snapshot().sheets[1]!, id: "new", name: "New", tables: [on("new")] };
    const edits: DocumentOp[] = [
      { op: "addTable", table: on("data") },
      { op: "addTable", table: on("summary") },
      { op: "addTable", table: { ...on("summary"), id: "new", range: reversed } },
      { op: "addSheet", sheet: added_sheet },
    ];
    for (const edit of edits) {
      expect(store.applyTransaction({ patches: [edit] }).status).not.toBe("applied");
      expect(store.getWorkbook().sheets.map((sheet) => sheet.tables ?? [])).toEqual([
        [table()],
        [],
      ]);
    }
    store.dispose();

    const twice = workbook([table()]);
    twice.sheets[1]!.tables = [on("summary")];
    expect(() => new SheetwriteStore(twice)).toThrow("invalid workbook table");
  });

  it.each([
    ["markup attribute names", xml("autoFilter", { ref: "A1:B4", 'ref" injected="1': "A1:B4" })],
    ["foreign elements", xml("autoFilter", { ref: "A1:B4" }, [xml("script")])],
    [
      "raw differential-style indices",
      xml("autoFilter", { ref: "A1:B4" }, [
        xml("filterColumn", { colId: "0" }, [xml("colorFilter", { dxfId: "0" })]),
      ]),
    ],
    ["XML control characters", xml("autoFilter", { ref: "A1:B4" }, [], "\u0000")],
    ["oversized text", xml("autoFilter", { ref: "A1:B4" }, [], "x".repeat(1_048_577))],
  ])("rejects unsafe table-rule %s before snapshot allocation", (_name, auto_filter) => {
    const candidate = { ...table(), autoFilter: auto_filter };
    expect(validateWorkbookSnapshot(snapshot([candidate])).ok).toBe(false);
  });

  it("takes a whole edit back when a later table has a taken name", () => {
    const store = new SheetwriteStore(workbook([table()]));
    const start = store.exportSnapshot();
    const value = { kind: "literal", value: 1 } as const;
    const patches: DocumentOp[] = [
      { op: "set", addr: { sheet: "summary", row: 0, col: 0 }, value },
      {
        op: "addTable",
        table: { ...table(), id: "new", range: { ...table().range, sheet: "summary" } },
      },
    ];

    expect(store.applyTransaction({ patches }).status).toBe("rejected");

    expect(store.exportSnapshot()).toEqual(start);
    store.dispose();
  });

  it("leaves no trace of a sheet that is refused for its table", () => {
    const store = new SheetwriteStore(workbook([table()]));
    const at = { sheet: "summary", row: 0, col: 0 };
    store.applyTransaction({
      patches: [{ op: "set", addr: at, value: { kind: "formula", src: "=New!A1" } }],
    });
    const taken = { ...table(), range: { ...table().range, sheet: "new" } };
    const free = { ...taken, id: "free", name: "Free" };
    const { start, end } = taken.range;
    const without_data = { ...free, range: { ...taken.range, end: { ...end, row: start.row } } };
    const under_table = { r0: start.row, c0: start.col, r1: start.row, c1: end.col };
    for (const refused of [
      { tables: [taken] },
      { tables: [without_data] },
      { tables: [free], merges: [under_table] },
    ]) {
      const sheet = { ...snapshot().sheets[1]!, id: "new", name: "New", ...refused };
      const { status } = store.applyTransaction({ patches: [{ op: "addSheet", sheet }] });
      expect(status).not.toBe("applied");
      expect(store.getFormula(at)).toBe("=New!A1");
    }
    store.dispose();
  });

  it("doesn't open a workbook whose table couldn't be saved", () => {
    const too_long = table();
    too_long.columns[0]!.name = "x".repeat(40_000);
    expect(() => new SheetwriteStore(workbook([too_long]))).toThrow("invalid workbook table");
  });

  it("checks a saved table's names as strictly as an edit does", () => {
    const changes = (length: number): ((table: WorkbookTable) => void)[] => [
      (saved) => (saved.name = "x".repeat(length)),
      (saved) => (saved.columns[0]!.id = "x".repeat(length)),
      (saved) => (saved.columns[0]!.name = "x".repeat(length)),
    ];
    const accepted = (change: (table: WorkbookTable) => void) => {
      const saved = table();
      change(saved);
      const store = new SheetwriteStore(workbook());
      const { status } = store.applyTransaction({ patches: [{ op: "addTable", table: saved }] });
      store.dispose();
      return [validateWorkbookSnapshot(snapshot([saved])).ok, status === "applied"];
    };
    expect(changes(255).map(accepted)).toEqual(Array(3).fill([true, true]));
    expect(changes(256).map(accepted)).toEqual(Array(3).fill([false, false]));

    const names = ["A1", "XFE1", "R1C1", "a b", "1a", "a?b", "a$", "a ", "a\t"];
    const named = names.map((name) => accepted((saved) => (saved.name = name)));
    expect(named).toEqual(names.map(() => [false, false]));

    const same_columns = accepted((saved) => {
      saved.columns[0]!.name = "Maße";
      saved.columns[1]!.name = "Masse";
    });
    expect(same_columns).toEqual([false, false]);
  });

  it("takes a totals-row label as long as a cell's text", () => {
    const labelled = (length: number) => {
      const candidate = table();
      const column = candidate.columns[0];
      if (!column) throw new Error("table fixture has no first column");
      column.totalsRowLabel = "x".repeat(length);
      return validateWorkbookSnapshot(snapshot([candidate])).ok;
    };
    expect([labelled(32_767), labelled(32_768)]).toEqual([true, false]);
  });

  it("updates and explicitly removes persisted table rules without losing column formulas", () => {
    const candidate = table();
    const column = candidate.columns[0];
    if (!column) throw new Error("table fixture has no first column");
    column.calculatedColumnFormula = xml(
      "calculatedColumnFormula",
      { array: "0" },
      [],
      "[@Quantity]*2",
    );
    const auto_filter = xml("autoFilter", { ref: "A1:B4" });
    const sort_state = xml("sortState", { ref: "A2:B4", caseSensitive: "1" }, [
      xml("sortCondition", { ref: "A2:A4", descending: "1" }),
    ]);
    const store = new SheetwriteStore(workbook([candidate]));
    expect(
      store.applyTransaction({
        patches: [
          {
            op: "updateTable",
            sheet: "data",
            tableId: candidate.id,
            patch: { autoFilter: auto_filter, sortState: sort_state },
          },
        ],
      }).status,
    ).toBe("applied");
    expect(store.getWorkbook().sheets[0]?.tables?.[0]).toMatchObject({
      autoFilter: auto_filter,
      sortState: sort_state,
    });
    expect(
      store.applyTransaction({
        patches: [
          {
            op: "updateTable",
            sheet: "data",
            tableId: candidate.id,
            patch: { autoFilter: null, sortState: null },
          },
        ],
      }).status,
    ).toBe("applied");
    const updated = store.getWorkbook().sheets[0]?.tables?.[0];
    expect(updated?.autoFilter).toBeUndefined();
    expect(updated?.sortState).toBeUndefined();
    expect(updated?.columns[0]?.calculatedColumnFormula).toEqual(column.calculatedColumnFormula);
    store.dispose();
  });

  it("moves filter and sort rules with their columns and drops rules on deleted columns", () => {
    const candidate: WorkbookTable = {
      ...table(),
      autoFilter: xml("autoFilter", { ref: "A1:B4" }, [
        xml("filterColumn", { colId: "0" }),
        xml("filterColumn", { colId: "1" }),
      ]),
      sortState: xml("sortState", { ref: "A2:B4" }, [xml("sortCondition", { ref: "B2:B4" })]),
    };
    const store = new SheetwriteStore(workbook([candidate]));
    const current = (): WorkbookTable | undefined => store.getWorkbook().sheets[0]?.tables?.[0];
    const filter_columns = (): (string | undefined)[] | undefined =>
      current()?.autoFilter?.children.map((child) => child.attributes.colId);

    store.applyTransaction({
      patches: [
        {
          op: "addColumns",
          sheet: "data",
          at: 1,
          columns: [{ key: "inserted", header: "Inserted", width: 100 }],
        },
      ],
    });
    expect(filter_columns()).toEqual(["0", "2"]);
    expect(current()?.autoFilter?.attributes.ref).toBe("A1:C4");
    expect(current()?.sortState?.attributes.ref).toBe("A2:C4");
    expect(current()?.sortState?.children[0]?.attributes.ref).toBe("C2:C4");

    store.applyTransaction({ patches: [{ op: "removeColumns", sheet: "data", at: 0, count: 1 }] });
    expect(filter_columns()).toEqual(["1"]);
    expect(current()?.sortState?.children[0]?.attributes.ref).toBe("B2:B4");

    store.applyTransaction({ patches: [{ op: "removeColumns", sheet: "data", at: 1, count: 1 }] });
    expect(filter_columns()).toEqual([]);
    expect(current()?.sortState).toBeUndefined();
    store.dispose();
  });

  it("keeps a moved table column's metadata and its filter rule", () => {
    const candidate = table();
    const amount = candidate.columns[0];
    if (!amount) throw new Error("table fixture has no first column");
    amount.totalsRowLabel = "Total";
    amount.calculatedColumnFormula = xml("calculatedColumnFormula", {}, [], "[@Quantity]*2");
    candidate.autoFilter = xml("autoFilter", { ref: "A1:B4" }, [
      xml("filterColumn", { colId: "0" }),
    ]);
    const store = new SheetwriteStore(workbook([candidate]));
    expect(
      store.applyTransaction({
        patches: [{ op: "moveColumns", sheet: "data", from: 0, count: 1, to: 1 }],
      }).status,
    ).toBe("applied");
    const moved = store.getWorkbook().sheets[0]?.tables?.[0];
    expect(moved?.columns.map((column) => column.id)).toEqual(["quantity-id", "amount-id"]);
    expect(moved?.columns[1]).toEqual(amount);
    expect(moved?.autoFilter?.children.map((child) => child.attributes.colId)).toEqual(["1"]);
    store.dispose();
  });

  it("refuses a column move that would split a table", () => {
    const single: WorkbookTable = {
      id: "table-single",
      name: "Single",
      range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } },
      columns: [{ id: "single-id", name: "Single" }],
      headerRow: true,
      totalsRow: false,
    };
    const wide: WorkbookTable = {
      id: "table-wide",
      name: "Wide",
      range: { sheet: "data", start: { row: 0, col: 1 }, end: { row: 3, col: 2 } },
      columns: [
        { id: "left-id", name: "Left" },
        { id: "right-id", name: "Right" },
      ],
      headerRow: true,
      totalsRow: false,
    };
    const store = new SheetwriteStore(workbook([single, wide]));
    // Column A would land between the two columns of `Wide`.
    expect(
      store.applyTransaction({
        patches: [{ op: "moveColumns", sheet: "data", from: 0, count: 1, to: 1 }],
      }).status,
    ).toBe("rejected");
    const sheet = store.getWorkbook().sheets[0];
    if (!sheet) throw new Error("data sheet is missing");
    expect(sheet.tables?.map((candidate) => candidate.range)).toEqual([single.range, wide.range]);
    store.dispose();
  });

  it("preserves stable identities across row and column structure changes", () => {
    const store = new SheetwriteStore(workbook([table()]));
    store.applyTransaction({ patches: [{ op: "addRows", sheet: "data", at: 2, count: 1 }] });
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range.end.row).toBe(4);
    store.applyTransaction({ patches: [{ op: "removeRows", sheet: "data", at: 2, count: 1 }] });
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range.end.row).toBe(3);

    store.applyTransaction({
      patches: [
        {
          op: "addColumns",
          sheet: "data",
          at: 1,
          columns: [{ key: "inserted", header: "Inserted", width: 100 }],
        },
      ],
    });
    const inserted = store.getWorkbook().sheets[0]!.tables![0]!;
    expect(inserted.columns.map((column) => column.id)).toEqual([
      "amount-id",
      "column-3",
      "quantity-id",
    ]);
    expect(inserted.range.end.col).toBe(2);

    store.applyTransaction({
      patches: [{ op: "removeColumns", sheet: "data", at: 1, count: 1 }],
    });
    expect(store.getWorkbook().sheets[0]!.tables![0]!.columns.map((column) => column.id)).toEqual([
      "amount-id",
      "quantity-id",
    ]);

    store.applyTransaction({
      patches: [{ op: "renameSheet", sheet: "data", name: "Renamed Data" }],
    });
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range.sheet).toBe("data");
    store.dispose();
  });

  it("rebases table ranges through structure and conflicts on one stable identity", () => {
    const rebased_table = table();
    rebased_table.range = {
      sheet: "data",
      start: { row: 2, col: 0 },
      end: { row: 5, col: 1 },
    };
    const local: DocumentOp[] = [{ op: "addTable", table: rebased_table }];
    expect(
      rebaseDocumentOperations(local, [{ op: "addRows", sheet: "data", at: 0, count: 2 }]),
    ).toEqual({
      status: "rebased",
      operations: [
        {
          op: "addTable",
          table: {
            ...table(),
            ...rebased_table,
            range: {
              sheet: "data",
              start: { row: 4, col: 0 },
              end: { row: 7, col: 1 },
            },
          },
        },
      ],
    });

    const conflict = rebaseDocumentOperations(
      [{ op: "removeTable", sheet: "data", tableId: "table-sales" }],
      [
        {
          op: "updateTable",
          sheet: "data",
          tableId: "table-sales",
          patch: { name: "Revenue" },
        },
      ],
    );
    expect(conflict.status).toBe("conflict");
  });
});
