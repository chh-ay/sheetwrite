// Excel's in-grid PivotTable interactions read the output the full engine
// computes, and engine selection is process-wide, so `full-engine.test.ts`
// runs this file apart from the default-engine suites.
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import * as formulas from "@sheetwrite/formulas";

import {
  type ContextMenuItem,
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { pivotMenu } from "../src/panels/panel-controller.js";
import { editPivotCell, pivotDataFormula } from "../src/panels/pivot-actions.js";
import { showPivotDetails } from "../src/panels/pivot-drill.js";
import { installCanvasTestStubs } from "../src/testing.js";

beforeAll(async () => {
  await initSheetwrite({ engine: formulas });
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

const REGION = 0;
const SEGMENT = 1;
const QUARTER = 2;
const AMOUNT = 3;
const HEADERS = ["Region", "Segment", "Quarter", "Amount"];
const ORDERS: readonly (readonly [string, string, string, number])[] = [
  ["East", "Retail", "Q1", 10],
  ["West", "Online", "Q2", 8],
  ["North", "Retail", "Q1", 6],
  ["East", "Online", "Q2", 5],
  ["East", "Retail", "Q1", 2],
];

/**
 * Sales by region down and quarter across, on Report at A1. Excel's compact
 * layout: "Sum of Amount" and "Column Labels" in row 1, "Row Labels" and the
 * quarters in row 2, then East, North, West and Grand Total.
 */
function sales_pivot(changes: Partial<PivotDefinition> = {}): PivotDefinition {
  return {
    id: "sales",
    name: "Sales",
    source: { table: "orders" },
    anchor: { row: 0, col: 0 },
    rows: [REGION],
    columns: [QUARTER],
    values: [{ field: AMOUNT, aggregation: "SUM" }],
    ...changes,
  };
}

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

function mount(pivot: PivotDefinition = sales_pivot()): Grid {
  const columns = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 100,
      type: "text" as const,
    }));
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 10,
        columns: columns(4),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: {
              sheet: "data",
              start: { row: 0, col: 0 },
              end: { row: ORDERS.length, col: 3 },
            },
            columns: HEADERS.map((name) => ({ id: name.toLowerCase(), name })),
            headerRow: true,
            totalsRow: false,
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: ORDERS.length + 1,
            colCount: 4,
            cells: [
              ...HEADERS.map((header, col) => literal(0, col, header)),
              ...ORDERS.flatMap((order, row) =>
                order.map((value, col) => literal(row + 1, col, value)),
              ),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 20,
        columns: columns(8),
        pivots: [pivot],
        cells: [],
      },
    ],
  };
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 900, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 400, configurable: true });
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot);
  grids.push(grid);
  return grid;
}

const at = (row: number, col: number) => ({ sheet: "report", row, col });

/** The rows of the sheet Show Details added, as text, its header first. */
function details(grid: Grid): string[][] {
  const sheets = grid.store.getWorkbook().sheets;
  const sheet = sheets.find((candidate) => candidate.id !== "data" && candidate.id !== "report");
  const table = sheet?.tables?.[0];
  if (!sheet || !table) throw new Error("Show Details added no sheet with a table");
  const rows: string[][] = [];
  for (let row = table.range.start.row; row <= table.range.end.row; row++) {
    const cells: string[] = [];
    for (let col = table.range.start.col; col <= table.range.end.col; col++) {
      cells.push(grid.getCellText({ sheet: sheet.id, row, col }));
    }
    rows.push(cells);
  }
  return rows;
}

function labels(items: readonly ContextMenuItem[] | null): string[] {
  return (items ?? []).flatMap((item) => (item.label ? [item.label] : []));
}

describe("Show Details", () => {
  it("lists the source rows of a value on a new sheet left of the pivot, in one undo step", () => {
    const grid = mount();
    showPivotDetails(grid, at(2, 1));

    const sheets = grid.store.getWorkbook().sheets.map((sheet) => sheet.name);
    expect(sheets).toEqual(["Data", "Sheet3", "Report"]);
    expect(details(grid)).toEqual([
      HEADERS,
      ["East", "Retail", "Q1", "10"],
      ["East", "Retail", "Q1", "2"],
    ]);
    expect(grid.getActiveSheet()).not.toBe("report");
    grid.undo();
    expect(grid.store.getWorkbook().sheets).toHaveLength(2);
  });

  it("lists only the rows of shown items under a grand total, and nothing when the pivot turns details off", () => {
    const grid = mount(
      sales_pivot({ labelFilters: [{ field: REGION, op: "neq", value: "North" }] }),
    );
    showPivotDetails(grid, at(4, 3));
    expect(
      details(grid)
        .slice(1)
        .map((row) => row[0]),
    ).toEqual(["East", "West", "East", "East"]);

    const closed = mount(sales_pivot({ enableShowDetails: false }));
    showPivotDetails(closed, at(2, 1));
    expect(closed.store.getWorkbook().sheets).toHaveLength(2);
  });
});

describe("the PivotTable menu", () => {
  it("offers Excel's value commands on a value, and its field commands on a label, without the cell commands", () => {
    const grid = mount(sales_pivot({ rows: [REGION, SEGMENT] }));
    // A right-click selects its cell first.
    grid.setSelection({ kind: "cell", addr: at(2, 1) });
    const on_value = labels(pivotMenu(grid, at(2, 1)));
    expect(on_value).toContain('Remove "Sum of Amount"');
    expect(on_value).toContain("Summarize Values By");
    expect(on_value).toContain("Show Details");
    expect(on_value).toContain("Value Field Settings…");
    expect(on_value).not.toContain("Insert");
    expect(on_value).not.toContain("Delete");

    const on_label = labels(pivotMenu(grid, at(2, 0)));
    expect(on_label).toEqual(
      expect.arrayContaining(['Subtotal "Region"', 'Remove "Region"', "Field Settings…", "Move"]),
    );
  });
});

describe("typing over a pivot", () => {
  it("names a value field from its caption, and refuses a source field's name", () => {
    const grid = mount();
    editPivotCell(grid, at(0, 0), "Revenue");
    expect(grid.getPivots("report")[0]?.values[0]?.name).toBe("Revenue");
    editPivotCell(grid, at(0, 0), "amount");
    expect(grid.getPivots("report")[0]?.values[0]?.name).toBe("Revenue");
  });
});

describe("Generate GetPivotData", () => {
  it("writes the GETPIVOTDATA call of a value, which returns that value", () => {
    const grid = mount();
    const formula = pivotDataFormula(grid, at(2, 1), "report");
    expect(formula).toBe('GETPIVOTDATA("Amount",$A$1,"Region","East","Quarter","Q1")');
    expect(pivotDataFormula(grid, at(5, 3), "data")).toBe('GETPIVOTDATA("Amount",Report!$A$1)');
    expect(pivotDataFormula(grid, at(2, 0), "report")).toBeNull();

    grid.applyTransaction({
      patches: [{ op: "set", addr: at(10, 0), value: { kind: "formula", src: `=${formula}` } }],
    });
    expect(grid.getCellText(at(10, 0))).toBe("12");
  });
});
