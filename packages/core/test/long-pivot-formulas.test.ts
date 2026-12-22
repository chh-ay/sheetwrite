import { afterEach, beforeEach, describe, expect, it } from "bun:test";

import {
  initSheetwrite,
  PIVOT_CALCULATED_FIELD_BASE,
  releaseEngineMemory,
  SheetwriteStore,
} from "../src/index.js";
import type { PivotDefinition, Range } from "../src/index.js";

/** The most characters of a measure or a calculated field. */
const FORMULA_LENGTH = 8_192;
const MEASURE_SOURCE: PivotDefinition["source"] = {
  model: {
    table: "orders",
    fields: [
      { table: "orders", column: "region" },
      { table: "orders", column: "amount" },
    ],
  },
};

const range = (sheet: string, rows: number): Range => ({
  sheet,
  start: { row: 0, col: 0 },
  end: { row: rows, col: 1 },
});

/** `head`, then as many `part`s as a formula has room for, then `tail`. */
function longest(head: string, part: string, tail = ""): string {
  const room = FORMULA_LENGTH - head.length - tail.length;
  return head + part.repeat(Math.floor(room / part.length)) + tail;
}

let store: SheetwriteStore;

beforeEach(async () => {
  await initSheetwrite();
  const columns = ["a", "b", "c"].map((key) => ({
    key,
    header: key,
    width: 80,
    type: "text" as const,
  }));
  store = new SheetwriteStore({
    activeSheet: "data",
    sheets: [
      {
        id: "data",
        name: "Data",
        rowCount: 5,
        columns,
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: range("data", 2),
            columns: [
              { id: "region", name: "Region" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
      },
      { id: "report", name: "Report", rowCount: 10, columns },
    ],
  });
  const cells: (string | number)[][] = [
    ["Region", "Amount"],
    ["East", 1],
    ["West", 2],
  ];
  store.applyTransaction({
    patches: cells.flatMap((row, r) =>
      row.map((value, col) => ({
        op: "set" as const,
        addr: { sheet: "data", row: r, col },
        value: { kind: "literal" as const, value },
      })),
    ),
  });
});

afterEach(async () => {
  store.dispose();
  // An engine that ran out of stack must not reach the next test.
  await releaseEngineMemory();
});

/** The grand total of a pivot over `source` with one value field. */
function total(pivot: Pick<PivotDefinition, "source" | "values" | "calculatedFields">) {
  const definition = { id: "p", name: "P", anchor: { row: 0, col: 0 }, rows: [0], columns: [] };
  expect(store.setPivot({ ...definition, ...pivot }, "report").status).toBe("applied");
  const shown = store.getPivotResult("report", "p")?.cells.at(-1);
  expect(store.getCell({ sheet: "data", row: 1, col: 1 })?.resolved).toBe(1);
  return shown;
}

function set_measures(formulas: readonly string[]): string {
  formulas.forEach((formula, index) => {
    const id = `m${index}`;
    expect(store.setMeasure({ id, name: id, table: "orders", formula }).status).toBe("applied");
  });
  return `m${formulas.length - 1}`;
}

describe("a measure as long as Excel allows", () => {
  it.each([
    ["additions", longest("=1", "+1"), 4_096],
    ["conditions", longest("=TRUE", "&&TRUE"), true],
    ["joined texts", longest("=1", "&1"), "1".repeat(4_096)],
    ["powers", longest("=1", "^1"), "#VALUE!"],
    ["NOT in a row", longest("=", "NOT ", "TRUE"), "#VALUE!"],
    ["signs", longest("=", "+-", "1"), "#VALUE!"],
    ["variables", longest("=", "VAR a=1 ", "RETURN a"), "#VALUE!"],
    ["200 functions", `=${"ABS(1+".repeat(200)}1${")".repeat(200)}`, 201],
    ["250 functions", `=${"CALCULATE(".repeat(250)}1${")".repeat(250)}`, 1],
  ])("leaves the workbook readable with %s", (_, formula, expected) => {
    const measure = set_measures([formula]);
    expect(total({ source: MEASURE_SOURCE, values: [{ measure }] })).toBe(expected);
  });

  it("calculates 20 measures that use one another, each a long sum", () => {
    const measure = set_measures(
      Array.from({ length: 20 }, (_, index) => {
        const first = index === 0 ? "SUM(Orders[Amount])" : `[m${index - 1}]`;
        return `=${first}${"+1".repeat(100)}`;
      }),
    );
    expect(total({ source: MEASURE_SOURCE, values: [{ measure }] })).toBe(2_003);
  });
});

it.each([
  ["additions", longest("=Amount", "+1"), 4_095],
  ["percent signs", longest("=Amount", "%"), 0],
  ["64 functions", `=${"ABS(1+".repeat(64)}Amount${")".repeat(64)}`, 67],
  ["100 brackets", `=${"(".repeat(100)}Amount${")".repeat(100)}`, "#NAME?"],
])("a calculated field with %s leaves the workbook readable", (_, formula, expected) => {
  const shown = total({
    source: { range: range("data", 2) },
    values: [{ field: PIVOT_CALCULATED_FIELD_BASE, aggregation: "SUM" }],
    calculatedFields: [{ name: "Long", formula }],
  });
  expect(shown).toBe(expected);
});
