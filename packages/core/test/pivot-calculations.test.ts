import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  PIVOT_CALCULATED_FIELD_BASE,
  PIVOT_GROUP_FIELD_BASE,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { installCanvasTestStubs } from "../src/testing.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore: () => void;
const grids: Grid[] = [];
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

/** Date, Region, Amount and Cost in A1:D5: four sales over 2024 and 2025. */
function mount(pivot: PivotDefinition): Grid {
  const sales: [number, string, number, number][] = [
    [45_306, "East", 10, 4],
    [45_332, "East", 20, 5],
    [45_342, "West", 30, 6],
    [45_662, "West", 40, 8],
  ];
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "data" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 12,
        columns: ["a", "b", "c", "d", "e", "f", "g", "h"].map((key) => ({
          key,
          header: key,
          width: 80,
          type: "text" as const,
        })),
        pivots: [pivot],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 5,
            colCount: 4,
            cells: [
              ...["Date", "Region", "Amount", "Cost"].map((header, col) => literal(0, col, header)),
              ...sales.flatMap((sale, row) =>
                sale.map((value, col) => literal(row + 1, col, value)),
              ),
            ],
          },
        ],
      },
    ],
  };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot);
  grids.push(grid);
  return grid;
}

const base: PivotDefinition = {
  id: "sales",
  name: "Sales",
  source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 4, col: 3 } } },
  anchor: { row: 0, col: 5 },
  rows: [1],
  columns: [],
  values: [{ field: 2, aggregation: "SUM" }],
};

/** The output column `col` of the pivot, row by row. */
function column(grid: Grid, col: number): unknown[] {
  const result = grid.getPivotResult("data", "sales");
  if (result?.status !== "ok") throw new Error(`pivot ${result?.status ?? "missing"}`);
  return Array.from({ length: result.rows }, (_, row) => result.cells[row * result.cols + col]);
}

it("groups dates by years and months, shows values as a share, sums calculated fields and sorts by value, as Excel does", () => {
  const by_month = mount({
    ...base,
    rows: [PIVOT_GROUP_FIELD_BASE, PIVOT_GROUP_FIELD_BASE + 1],
    groups: [
      { field: 0, dates: { by: "years" } },
      { field: 0, dates: { by: "months" } },
    ],
  });
  expect(column(by_month, 0)).toEqual([
    "Row Labels",
    "2024",
    "Jan",
    "Feb",
    "2025",
    "Jan",
    "Grand Total",
  ]);

  const shares = mount({
    ...base,
    values: [
      { field: 2, aggregation: "SUM", showValuesAs: { calculation: "percentOfGrandTotal" } },
      { field: PIVOT_CALCULATED_FIELD_BASE, aggregation: "SUM" },
    ],
    calculatedFields: [{ name: "Margin", formula: "=(Amount - Cost) / Amount" }],
    sort: [{ axis: "rows", field: 1, descending: true, byValue: { value: 0 } }],
  });
  // West sells 70 of 100 and East 30, so West sorts first.
  expect(column(shares, 0)).toEqual(["Row Labels", "West", "East", "Grand Total"]);
  expect(column(shares, 1)).toEqual(["Sum of Amount", 0.7, 0.3, 1]);
  expect(column(shares, 2)).toEqual(["Sum of Margin", 0.8, 0.7, 0.77]);
  const window = shares.store.getVisibleWindow("data", { start: 1, end: 2 }, [6]);
  expect(window.styles[window.styleIds[0] ?? 0]?.numberFormat).toBe("0.00%");
});

it("sorts by value in a grouped column's item, as an Excel file names it by its key", () => {
  // A sort scope read from Excel names a year by its key, 2025. Sorted
  // ascending by 2025, West (40) comes first and East, which sold nothing
  // in 2025, last; by the grand total East (30) would come first.
  const sorted = mount({
    ...base,
    anchor: { row: 6, col: 0 },
    columns: [PIVOT_GROUP_FIELD_BASE],
    groups: [{ field: 0, dates: { by: "years" } }],
    sort: [{ axis: "rows", field: 1, descending: false, byValue: { value: 0, column: [2025] } }],
  });
  expect(column(sorted, 0)).toEqual(["Sum of Amount", "Row Labels", "West", "East", "Grand Total"]);
});
