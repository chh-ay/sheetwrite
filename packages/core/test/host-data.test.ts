import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import { CellTexts } from "../src/cell-texts.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { type HostValue, plainNumber, readHostTexts } from "../src/host-data.js";
import { ENTRY_NUMBER, readColumnTexts } from "../src/number-texts.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type {
  CellScalar,
  ColumnarData,
  DataColumnType,
  Problem,
  RowData,
  Workbook,
} from "../src/types.js";
import { mountHost } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

function read(type: DataColumnType | undefined, texts: readonly HostValue[]): readonly HostValue[] {
  const values = [...texts];
  readHostTexts(values, type);
  return values;
}

const LEAP_DAY = 45_351;

describe("texts of host data", () => {
  it("reads numbers and amounts with every digit, and keeps the rest as text", () => {
    const texts = ["1234.50", " 7 ", "1,234.5", "-3", "1e5", "0.30000000000000004", "", "TRUE"];
    const numbers = [1234.5, 7, 1234.5, -3, 100_000, 0.1 + 0.2, null, true];
    expect(read("number", texts)).toEqual(numbers);
    expect(read("number", ["$1,234.50", "($5)"])).toEqual([1234.5, -5]);

    expect(read("number", ["5\n", "\t1,5 "])).toEqual([5, "\t1,5 "]);

    // 59,00 was 5,900 before, and 1,2,3 was 123.
    const kept = ["59,00", "1,2,3", "£5", "5 apples", "=1+1", "1/5/2025"];
    expect(read("number", kept)).toEqual(kept);
  });

  it("reads a plain number as the engine does", () => {
    const parts = [
      "0",
      "1",
      "9",
      "007",
      "123",
      "45678901234567890",
      ".",
      "-",
      "e",
      "E-",
      "+",
      " ",
      "x",
    ];
    let state = 7;
    const next = (limit: number) => {
      state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
      return (state >>> 16) % limit;
    };
    const texts = Array.from({ length: 100_000 }, () =>
      Array.from({ length: 1 + next(6) }, () => parts[next(parts.length)]).join(""),
    );
    const numbers = texts.map(plainNumber);
    const plain = texts.filter((_, index) => !Number.isNaN(numbers[index]));

    const engine = readColumnTexts(CellTexts.from(plain), false);
    const differing = plain.filter(
      (text, index) =>
        engine[2 * index] !== ENTRY_NUMBER || !Object.is(engine[2 * index + 1], plainNumber(text)),
    );
    expect(differing).toEqual([]);
    expect(plain.length).toBeGreaterThan(20_000);
    expect(["0x10", "-Infinity", "1e999", "", " 5", "$5"].map(plainNumber)).toEqual(
      Array.from({ length: 6 }, () => Number.NaN),
    );
  });

  it("reads dates as Excel does in US English, ISO times and serials", () => {
    const cases: readonly (readonly [string, HostValue])[] = [
      ["1900-02-29", 60],
      ["1900-02-29 18:00", 60.75],
      ["02/29/1900", 60],
      ["1900-03-01", 61],
      [" 2024-02-29 ", LEAP_DAY],
      ["2024-02-29T23:59:58", LEAP_DAY + (23 * 3600 + 59 * 60 + 58) / 86_400],
      ["04/05/2024", LEAP_DAY + 36],
      ["45351", LEAP_DAY],
      ["45351.5", LEAP_DAY + 0.5],
      ["25/12/2026", "25/12/2026"],
      ["2023-02-29", "2023-02-29"],
      ["2024-13-01", "2024-13-01"],
      ["not a date", "not a date"],
    ];
    expect(
      read(
        "date",
        cases.map(([text]) => text),
      ),
    ).toEqual(cases.map(([, value]) => value));
  });

  it("reads only blanks and booleans in other columns", () => {
    const texts = ["5", " x ", "1/5/2025", "  ", "false", "=A1"];
    expect(read(undefined, texts)).toEqual(["5", " x ", "1/5/2025", null, false, "=A1"]);
  });
});

function workbook(row_count: number): Workbook {
  return {
    activeSheet: "s",
    sheets: [
      {
        id: "s",
        name: "Order list",
        rowCount: row_count,
        columns: [
          { key: "price", header: "Price", width: 100 },
          { key: "due", header: "Due", width: 100 },
        ],
      },
    ],
  };
}

const COLUMN_TYPES = { price: "number", due: "date" } as const;

const PRICE_PROBLEM = {
  code: "not-converted",
  severity: "warning",
  at: "'Order list'!A2",
  count: 2,
  places: ["'Order list'!A2", "'Order list'!A3"],
  message: 'Column A holds numbers, but "59,00" isn\'t one and stays text.',
} as const;

describe("texts with a space, a tab or a line break around them", () => {
  const cases: readonly (readonly [DataColumnType, readonly string[], readonly CellScalar[]])[] = [
    ["number", ["n/a ", "open", "closed"], ["n/a ", "open", "closed"]],
    ["number", ["1", "\t5", "3", "\n1,234 ", "x"], [1, 5, 3, 1234, "x"]],
    ["number", ["\t12.50", " \t", "$5\n", "late"], [12.5, null, 5, "late"]],
    ["date", ["soon ", "later", "2026-01-15\n", "never"], ["soon ", "later", 46_037, "never"]],
  ];

  it.each(cases)("keep their rows in a %s column: %j", (type, texts, expected) => {
    const columns = [{ key: "a", header: "A", width: 90 }];
    const book = () => ({
      activeSheet: "s",
      sheets: [{ id: "s", name: "S", rowCount: texts.length, columns: [...columns] }],
    });
    const quiet = { onDataProblem: () => {} };
    const loaded = (store: SheetwriteStore) => {
      const values = texts.map((_, row) => store.getCell({ sheet: "s", row, col: 0 }).resolved);
      store.dispose();
      return values;
    };

    const data = { rowCount: texts.length, columns: { a: texts }, columnTypes: { a: type } };
    expect(loaded(new SheetwriteStore(book(), data, quiet))).toEqual([...expected]);

    const paged = new SheetwriteStore(book(), undefined, { storage: "paged", ...quiet });
    paged.loadPage(
      "s",
      { start: 0, columns: [{ start: 0, end: 1, keys: ["a"] }], rows: texts.map((a) => ({ a })) },
      undefined,
      { a: type },
    );
    expect(loaded(paged)).toEqual([...expected]);
  });
});

describe("the type of a data column", () => {
  const rows = [{ constructor: "007" }] as unknown as RowData[];
  const book = () => ({
    activeSheet: "s",
    sheets: [
      {
        id: "s",
        name: "S",
        rowCount: 1,
        columns: [{ key: "constructor", header: "A", width: 90 }],
      },
    ],
  });
  /** What the text 007 becomes as columnar data and as a page of a data source. */
  const loads: Record<string, (types: Record<string, DataColumnType>) => CellScalar> = {
    data: (types) => {
      const data = { rowCount: 1, columns: { constructor: ["007"] }, columnTypes: types };
      using store = new SheetwriteStore(book(), data as unknown as ColumnarData);
      return store.getCell({ sheet: "s", row: 0, col: 0 }).resolved;
    },
    page: (types) => {
      using store = new SheetwriteStore(book(), undefined, { storage: "paged" });
      const columns = [{ start: 0, end: 1, keys: ["constructor"] }];
      store.loadPage("s", { start: 0, columns, rows }, undefined, types);
      return store.getCell({ sheet: "s", row: 0, col: 0 }).resolved;
    },
  };

  it.each(Object.keys(loads))("is only what columnTypes says itself, in a %s", (kind) => {
    expect(loads[kind]!({})).toBe("007");
    expect(() => loads[kind]!({ constructor: "nubmer" as "number" })).toThrow(
      'The column "constructor" has the type "nubmer" in columnTypes. Use "number" or "date"',
    );
  });
});

describe("a text that doesn't fit its column", () => {
  it("is reported once for the column when columnar data loads", () => {
    const problems: Problem[] = [];
    const data = {
      rowCount: 3,
      columns: { price: ["5.5", "59,00", "£5"], due: ["2024-02-29"] },
      columnTypes: COLUMN_TYPES,
    };
    const store = new SheetwriteStore(workbook(3), data, {
      onDataProblem: (problem) => problems.push(problem),
    });

    const price = (row: number) => store.getCell({ sheet: "s", row, col: 0 }).resolved;
    expect([price(0), price(1), price(2)]).toEqual([5.5, "59,00", "£5"]);
    expect(problems).toMatchObject([PRICE_PROBLEM]);
    store.dispose();
  });

  it("is reported by the first page that has one", () => {
    const problems: Problem[] = [];
    const store = new SheetwriteStore(workbook(4), undefined, {
      storage: "paged",
      onDataProblem: (problem) => problems.push(problem),
    });
    const bands = [{ start: 0, end: 2, keys: ["price", "due"] }];
    const load = (start: number, rows: RowData[]) =>
      store.loadPage("s", { start, columns: bands, rows }, undefined, COLUMN_TYPES);
    load(0, [
      { price: "1", due: null },
      { price: "59,00", due: null },
    ]);
    load(2, [
      { price: "60,00", due: "2024-02-29" },
      { price: "2", due: null },
    ]);

    const value = (row: number, col: number) => store.getCell({ sheet: "s", row, col }).resolved;
    expect([value(0, 0), value(1, 0), value(2, 0), value(3, 0)]).toEqual([1, "59,00", "60,00", 2]);
    expect(value(2, 1)).toBe(LEAP_DAY);
    expect(problems.map(({ at }) => at)).toEqual(["'Order list'!A2"]);
    store.dispose();
  });

  it("stays readable in the grid until exactly its rows load without it", () => {
    const restore_stubs = installCanvasTestStubs();
    const store = new SheetwriteStore(workbook(4), undefined, {
      storage: "paged",
      onDataProblem: () => {},
    });
    const load = (start: number, price: string) =>
      store.loadPage(
        "s",
        {
          start,
          columns: [{ start: 0, end: 1, keys: ["price"] }],
          rows: [{ price }, { price: "2" }],
        },
        undefined,
        COLUMN_TYPES,
      );
    const grid = buildGrid(mountHost(), { workbook: store });
    const found = () => grid.getLoadProblems().map(({ at, places }) => places ?? at);

    load(2, "60,00");
    load(0, "59,00");
    expect(found()).toEqual([["'Order list'!A1", "'Order list'!A3"]]);
    load(0, "1");
    expect(found()).toEqual(["'Order list'!A3"]);
    // Rows 2 and 3 overlap the load of rows 3 and 4, whose first row had it.
    load(1, "2");
    expect(found()).toEqual([]);

    load(2, "60,00");
    load(3, "3");
    expect(found()).toEqual(["'Order list'!A3"]);
    load(1, "£5");
    expect(grid.getLoadProblems()).toMatchObject([
      { at: "'Order list'!A2", message: expect.stringContaining('"£5" isn\'t one') },
    ]);

    load(0, "59,00");
    using other = new SheetwriteStore(workbook(4));
    store.replaceSnapshot(other.exportSnapshot());
    expect(found()).toEqual([]);

    grid.destroy();
    store.dispose();
    restore_stubs();
  });

  it("reaches a grid listener added after the load, and the console", async () => {
    const restore_stubs = installCanvasTestStubs();
    const warn = spyOn(console, "warn").mockImplementation(() => {});
    try {
      const data = {
        rowCount: 3,
        columns: { price: ["5.5", "59,00", "£5"] },
        columnTypes: COLUMN_TYPES,
      };
      const grid = buildGrid(mountHost(), { workbook: workbook(3), data });
      const problems: Problem[] = [];
      grid.on("data-problem", (problem) => problems.push(problem));
      await Promise.resolve();

      expect(problems).toMatchObject([PRICE_PROBLEM]);
      expect(warn).toHaveBeenCalledTimes(1);
      grid.destroy();
    } finally {
      warn.mockRestore();
      restore_stubs();
    }
  });
});
