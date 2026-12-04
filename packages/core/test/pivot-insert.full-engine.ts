// Insert › PivotTable and pivot placement need the full engine, and engine
// selection is process-wide, so `full-engine.test.ts` runs this file apart
// from the default-engine suites.
import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import * as formulas from "@sheetwrite/formulas";

import {
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { insertPivot } from "../src/panels/panel-controller.js";
import { pivotSourceText } from "../src/panels/pivot-source.js";
import { pivotInsertForm } from "../src/ribbon/pivot-insert-form.js";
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

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

const ORDERS_RANGE = { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } };
const LIST_RANGE = { sheet: "data", start: { row: 0, col: 3 }, end: { row: 3, col: 4 } };

/** A pivot over the plain list D1:E4, by its first field, summing its second. */
const by_name = (
  id: string,
  sheet: string,
  anchor: { row: number; col: number },
): PivotDefinition => ({
  id,
  name: id,
  source: { range: { ...LIST_RANGE, sheet } },
  anchor,
  rows: [0],
  columns: [],
  values: [{ field: 1, aggregation: "SUM" }],
});

/**
 * Data: the table Orders in A1:B4 and a plain list in D1:E4. Report, a
 * worksheet with a pivot at A1, sits between Data and the dashboard Dash,
 * whose pivot is anchored at A1 as every dashboard pivot is.
 */
function snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "data" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 20,
        columns: ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"].map((key) => ({
          key,
          header: key,
          width: 80,
          type: "text" as const,
        })),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: ORDERS_RANGE,
            columns: [
              { id: "region", name: "Region" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 5,
            cells: [
              literal(0, 0, "Region"),
              literal(0, 1, "Amount"),
              literal(1, 0, "East"),
              literal(1, 1, 1),
              literal(2, 0, "West"),
              literal(2, 1, 2),
              literal(3, 0, "East"),
              literal(3, 1, 3),
              literal(0, 3, "Name"),
              literal(0, 4, "Score"),
              literal(1, 3, "Ann"),
              literal(1, 4, 5),
              literal(2, 3, "Bob"),
              literal(2, 4, 6),
              literal(3, 3, "Cy"),
              literal(3, 4, 7),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 3,
        columns: ["a", "b"].map((key) => ({
          key,
          header: key,
          width: 80,
          type: "text" as const,
        })),
        pivots: [{ ...by_name("names", "data", { row: 0, col: 0 }), rows: [] }],
        cells: [],
      },
      {
        id: "dash",
        name: "Dash",
        order: 2,
        kind: "dashboard",
        dashboard: {
          items: [{ id: "first", box: { x: 0, y: 0, w: 6, h: 6 }, kind: "pivot", pivot: "first" }],
        },
        rowCount: 0,
        columns: [],
        pivots: [
          {
            id: "first",
            name: "PivotTable1",
            source: { table: "orders" },
            anchor: { row: 0, col: 0 },
            rows: [0],
            columns: [],
            values: [],
          },
        ],
        cells: [],
      },
    ],
  };
}

const HOST_WIDTH = 800;
const HOST_HEIGHT = 600;

function mount(): Grid {
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: HOST_WIDTH, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: HOST_HEIGHT, configurable: true });
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot());
  grids.push(grid);
  return grid;
}

it("inserts a second pivot on a dashboard, where pivots place no cells", () => {
  const grid = mount();
  grid.setActiveSheet("dash");

  expect(insertPivot(grid, { kind: "dashboard", table: "orders" })).toBeNull();
  expect(grid.getPivots("dash")).toHaveLength(2);
  // A host setting a dashboard pivot at A1 directly is accepted too.
  const [first] = grid.getPivots("dash");
  if (first === undefined) throw new Error("the dashboard keeps its pivot");
  expect(grid.setPivot({ ...first, id: "direct" }, "dash").status).toBe("applied");
});

it("fills the Table/Range box from the current region around one selected cell, or its table", () => {
  const grid = mount();
  grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 2, col: 4 } });
  expect(pivotSourceText(grid)).toBe("Data!$D$1:$E$4");

  grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 1, col: 0 } });
  expect(pivotSourceText(grid)).toBe("Orders");

  grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 2, col: 4 } });
  expect(insertPivot(grid, { kind: "cell", text: "Data!H2" })).toBeNull();
  const inserted = grid.getPivots("data").at(-1);
  expect(inserted?.source).toEqual({ range: LIST_RANGE });
});

it("reads the Table/Range box, the workbook's Data Model and Add this data to the Data Model", () => {
  const grid = mount();
  const place = (anchor: string) => ({ kind: "cell" as const, text: anchor });
  const last = () => grid.getPivots("data").at(-1)?.source;
  // An empty pivot reserves Excel's 18 x 3 report box, so no two of these anchors share one.

  expect(
    insertPivot(grid, place("H2"), {
      data: { kind: "range", text: "orders" },
      addToDataModel: false,
    }),
  ).toBeNull();
  expect(last()).toEqual({ table: "orders" });

  expect(
    insertPivot(grid, place("K2"), {
      data: { kind: "range", text: "Orders" },
      addToDataModel: true,
    }),
  ).toBeNull();
  expect(last()).toEqual({
    model: {
      table: "orders",
      fields: [
        { table: "orders", column: "region" },
        { table: "orders", column: "amount" },
      ],
    },
  });

  expect(
    insertPivot(grid, place("A6"), { data: { kind: "model" }, addToDataModel: false }),
  ).toBeNull();
  expect(last()).toEqual({
    model: {
      table: "orders",
      fields: [
        { table: "orders", column: "region" },
        { table: "orders", column: "amount" },
      ],
    },
  });

  expect(
    insertPivot(grid, place("D6"), {
      data: { kind: "range", text: "Nowhere!" },
      addToDataModel: false,
    }),
  ).toBe("Reference isn't valid.");
});

it("builds the dialog's data choices with the box filled as Excel fills it", () => {
  const grid = mount();
  grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 1, col: 3 } });
  const form = pivotInsertForm(grid, "test");

  expect(form.data.querySelector("legend")?.textContent).toBe(
    "Choose the data that you want to analyze",
  );
  expect(form.sourceField.value).toBe("Data!$D$1:$E$4");
  expect(form.model.textContent).toContain("Add this data to the Data Model");
  expect(form.choice()).toEqual({
    data: { kind: "range", text: "Data!$D$1:$E$4" },
    addToDataModel: false,
  });
});

it("shows Excel's empty-PivotTable box until a field is added", () => {
  const grid = mount();
  grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 1, col: 0 } });
  expect(insertPivot(grid, { kind: "new-sheet" })).toBeNull();
  const placeholder = () => {
    grid.refresh();
    const box = document.querySelector<HTMLElement>(".sheetwrite-pivot-placeholder");
    return box !== null && box.style.display !== "none" ? box : null;
  };

  expect(placeholder()).not.toBeNull();
  const overlay = document.querySelector(".sheetwrite-overlay")?.textContent ?? "";
  expect(overlay).toContain("PivotTable");
  expect(overlay).toContain("To build a report, choose fields from the PivotTable Field List");

  const [pivot] = grid.getPivots(grid.getActiveSheet());
  if (pivot === undefined) throw new Error("the new sheet holds the pivot");
  // A Filters field takes a report filter row and a blank row above the
  // box, as in Excel, so the box starts two rows lower.
  const top = Number.parseFloat(placeholder()?.style.top ?? "");
  grid.setPivot({ ...pivot, filters: [{ field: 0, values: ["East"] }] });
  expect(Number.parseFloat(placeholder()?.style.top ?? "") - top).toBeGreaterThan(0);
  expect(grid.getPivotResult(grid.getActiveSheet(), pivot.id)?.pageRows).toBe(2);

  grid.setPivot({ ...pivot, rows: [0] });
  expect(placeholder()).toBeNull();
});

it("puts a pivot's new sheet to the left of the active sheet", () => {
  const grid = mount();
  grid.setActiveSheet("report");
  grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 1, col: 0 } });

  expect(insertPivot(grid, { kind: "new-sheet" })).toBeNull();
  const names = grid.store.getWorkbook().sheets.map((sheet) => sheet.name);
  expect(names).toEqual(["Data", "Sheet4", "Report", "Dash"]);
});

it("refuses a pivot anchored in another pivot's output with Excel's message", () => {
  const grid = mount();
  // The pivot at Report!A1 has no row fields: its caption and total fill A1:A2.
  const inside = by_name("inside", "data", { row: 1, col: 0 });
  const result = grid.setPivot(inside, "report");
  expect(result.status).toBe("rejected");
  expect(result.status === "rejected" ? result.issues[0]?.message : null).toBe(
    "A PivotTable report cannot overlap another PivotTable report.",
  );
});

it("grows a spreadsheet's rows and columns to fit pivot output, in the setPivot's undo step", () => {
  const grid = mount();
  const report = () => grid.store.getWorkbook().sheets.find((sheet) => sheet.id === "report");
  const [pivot] = grid.getPivots("report");
  if (pivot === undefined) throw new Error("Report keeps its pivot");

  // Names down the rows need more than Report's three rows; across, more than its two columns.
  expect(grid.setPivot({ ...pivot, rows: [0] }, "report").status).toBe("applied");
  const down = grid.getPivotResult("report", pivot.id);
  expect(down?.status).toBe("ok");
  expect(report()?.rowCount).toBe(down?.rows);
  grid.undo();
  expect(report()?.rowCount).toBe(3);
  expect(grid.getPivots("report")[0]?.rows).toEqual([]);

  expect(grid.setPivot({ ...pivot, columns: [0] }, "report").status).toBe("applied");
  const across = grid.getPivotResult("report", pivot.id);
  expect(across?.status).toBe("ok");
  expect(report()?.columns.length).toBe(across?.cols);
  grid.undo();
  expect(report()?.columns.length).toBe(2);
});
