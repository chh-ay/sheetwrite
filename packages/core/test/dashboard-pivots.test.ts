import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { dashboardPivotResult } from "../src/dashboard/dashboard-view.js";
import { dashboardsAddon } from "../src/dashboards.js";
import {
  createGridFromSnapshot,
  type DashboardExport,
  type Grid,
  initSheetwrite,
  resolveChartView,
  toXlsxWorkbook,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { setXlsxWorkbookBackend } from "../src/xlsx-slots.js";
import { dashboardShown } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [dashboardsAddon()] });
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

const text = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

const by_region = (anchor_row: number): PivotDefinition => ({
  id: anchor_row === 0 ? "on-dashboard" : "on-sheet",
  name: "By region",
  source: { table: "orders" },
  anchor: { row: anchor_row, col: 0 },
  rows: [0],
  columns: [],
  values: [{ field: 1, aggregation: "SUM" }],
});

/** Orders A1:B4 on Data, a worksheet pivot below it, and the same pivot on the dashboard Dash. */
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
        columns: ["a", "b"].map((key) => ({ key, header: key, width: 80, type: "text" as const })),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
            columns: [
              { id: "region", name: "Region" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
        pivots: [by_region(6)],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 2,
            cells: [
              text(0, 0, "Region"),
              text(0, 1, "Amount"),
              text(1, 0, "East"),
              text(1, 1, 1),
              text(2, 0, "West"),
              text(2, 1, 2),
              text(3, 0, "East"),
              text(3, 1, 3),
            ],
          },
        ],
      },
      {
        id: "dash",
        name: "Dash",
        order: 1,
        kind: "dashboard",
        dashboard: {
          items: [
            { id: "sales", box: { x: 0, y: 0, w: 6, h: 6 }, kind: "pivot", pivot: "on-dashboard" },
          ],
        },
        rowCount: 0,
        columns: [],
        // Dashboard pivots place no output, so they can share the anchor A1.
        pivots: [by_region(0), { ...by_region(0), id: "second" }],
        cells: [],
      },
    ],
  };
}

function mount(): Grid {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot());
  grids.push(grid);
  return grid;
}

it("computes a dashboard pivot without cells, equal to the same pivot on a worksheet, after edits", () => {
  const grid = mount();
  // A dashboard pivot places no output; the dashboard view reads its cells from the engine.
  const cells = (sheet: string, id: string) => {
    const result =
      sheet === "dash" ? dashboardPivotResult(grid, sheet, id) : grid.getPivotResult(sheet, id);
    expect(result?.status).toBe("ok");
    return result?.cells;
  };

  expect(cells("dash", "on-dashboard")).toEqual([
    "Row Labels",
    "Sum of Amount",
    "East",
    4,
    "West",
    2,
    "Grand Total",
    6,
  ]);
  expect(cells("dash", "on-dashboard")).toEqual(cells("data", "on-sheet"));
  expect(cells("dash", "second")).toEqual(cells("data", "on-sheet"));

  grid.applyTransaction({
    patches: [
      { op: "set", addr: { sheet: "data", row: 2, col: 1 }, value: { kind: "literal", value: 10 } },
    ],
  });
  expect(cells("dash", "on-dashboard")).toEqual(cells("data", "on-sheet"));

  grid.undo();
  expect(cells("dash", "on-dashboard")).toEqual(cells("data", "on-sheet"));
});

it("shows the pivot result as a table in the dashboard view", async () => {
  const grid = mount();
  grid.setActiveSheet("dash");
  await dashboardShown();

  const rows = [...document.querySelectorAll(".sheetwrite-dashboard-pivot tr")].map((row) =>
    [...row.children].map((cell) => cell.textContent),
  );
  expect(rows).toEqual([
    ["Row Labels", "Sum of Amount"],
    ["East", "4"],
    ["West", "2"],
    ["Grand Total", "6"],
  ]);
});

/** The workbook with a pivot of the measure Twice on the worksheet and one on the dashboard. */
function workbook_of_measures(): WorkbookSnapshot {
  const input = snapshot();
  input.workbook.dataModel = {
    relationships: [],
    measures: [{ id: "twice", name: "Twice", table: "orders", formula: "=SUM(Orders[Amount])*2" }],
  };
  const by_measure = (id: string, anchor_row: number): PivotDefinition => ({
    id,
    name: "Twice by region",
    source: {
      model: {
        table: "orders",
        fields: [
          { table: "orders", column: "region" },
          { table: "orders", column: "amount" },
        ],
      },
    },
    anchor: { row: anchor_row, col: 0 },
    rows: [0],
    columns: [],
    values: [{ measure: "twice" }],
  });
  const [data, dash] = input.sheets;
  if (data === undefined || dash === undefined) throw new Error("the fixture has two sheets");
  data.pivots = [by_measure("measure-on-sheet", 6)];
  dash.pivots = [by_measure("measure-on-dashboard", 0)];
  dash.dashboard = { items: [] };
  return input;
}

it("shows measure values in a dashboard pivot, equal to the same pivot on a worksheet", () => {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, workbook_of_measures());
  grids.push(grid);

  const on_sheet = grid.getPivotResult("data", "measure-on-sheet");
  const on_dashboard = dashboardPivotResult(grid, "dash", "measure-on-dashboard");
  expect(on_sheet?.status).toBe("ok");
  expect(on_dashboard?.cells).toEqual(on_sheet?.cells);
  expect(on_dashboard?.cells).toContain(8);
});

it("shows #REF! in pivots of measures once their table is deleted, and undo brings them back", () => {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, workbook_of_measures());
  grids.push(grid);
  const before = grid.getPivotResult("data", "measure-on-sheet");

  const { status } = grid.applyTransaction({
    patches: [{ op: "removeTable", sheet: "data", tableId: "orders" }],
  });

  expect(status).toBe("applied");
  expect(grid.getPivotResult("data", "measure-on-sheet")?.error).toBe("#REF!");
  expect(dashboardPivotResult(grid, "dash", "measure-on-dashboard")?.error).toBe("#REF!");

  grid.undo();
  expect(grid.getPivotResult("data", "measure-on-sheet")).toEqual(before);
});

it("charts only the chosen values of a dashboard pivot, measures included, as the pivot computes them", async () => {
  const input = snapshot();
  input.workbook.dataModel = {
    relationships: [],
    measures: [
      { id: "twice", name: "Twice", table: "orders", formula: "=SUM(Orders[Amount])*2" },
      {
        id: "share",
        name: "Share",
        table: "orders",
        formula: "=SUM(Orders[Amount])/CALCULATE(SUM(Orders[Amount]), ALL(Orders[Region]))",
      },
    ],
  };
  const dash = input.sheets[1];
  if (dash === undefined) throw new Error("the fixture has a dashboard");
  dash.pivots = [
    {
      id: "on-dashboard",
      name: "By region",
      source: {
        model: {
          table: "orders",
          fields: [
            { table: "orders", column: "region" },
            { table: "orders", column: "amount" },
          ],
        },
      },
      anchor: { row: 0, col: 0 },
      rows: [0],
      columns: [],
      values: [{ field: 1, aggregation: "SUM" }, { measure: "twice" }, { measure: "share" }],
    },
  ];
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, input);
  grids.push(grid);
  grid.setActiveSheet("dash");
  const { insertPivotChart: insert_pivot_chart } =
    await import("../src/panels/panel-controller.js");
  expect(insert_pivot_chart(grid, { kind: "column" })).toBe(true);
  const chart = grid.getCharts("dash")[0];
  if (chart === undefined) throw new Error("the chart was inserted");
  const points = () =>
    resolveChartView(grid.store, "dash", chart.id)?.series.map((series) => [
      series.name,
      series.categories,
      series.values,
    ]);

  // Orders: East 1 and 3, West 2. Each point is the pivot's cell for its region.
  expect(grid.setChart({ ...chart, pivotValues: [1, 2] }, "dash").status).toBe("applied");
  expect(points()).toEqual([
    ["Twice", ["East", "West"], [8, 4]],
    ["Share", ["East", "West"], [4 / 6, 2 / 6]],
  ]);
  expect(grid.setChart({ ...chart, pivotValues: [2] }, "dash").status).toBe("applied");
  expect(points()).toEqual([["Share", ["East", "West"], [4 / 6, 2 / 6]]]);

  grid.undo();
  expect(grid.getCharts("dash")[0]?.pivotValues).toEqual([1, 2]);
  grid.undo();
  expect(points()?.map(([name]) => name)).toEqual(["Sum of Amount", "Twice", "Share"]);
});

for (const { name, value, shown } of [
  {
    name: "its own number format",
    value: { field: 1, aggregation: "SUM" as const, numberFormat: "$#,##0.00" },
    shown: ["$4.00", "$2.00", "$6.00"],
  },
  {
    name: "a Show Values As share as a percentage",
    value: {
      field: 1,
      aggregation: "SUM" as const,
      showValuesAs: { calculation: "percentOfGrandTotal" as const },
    },
    shown: ["66.67%", "33.33%", "100.00%"],
  },
]) {
  it(`shows a value field in the dashboard view in ${name}`, async () => {
    const input = snapshot();
    const dash = input.sheets[1];
    if (dash === undefined) throw new Error("the fixture has a dashboard");
    dash.pivots = [{ ...by_region(0), values: [value] }];
    const host = document.createElement("div");
    document.body.appendChild(host);
    const grid = createGridFromSnapshot(host, input);
    grids.push(grid);
    grid.setActiveSheet("dash");
    await dashboardShown();

    const values = [...document.querySelectorAll(".sheetwrite-dashboard-pivot td")].map(
      (cell) => cell.textContent,
    );
    expect(values).toEqual(shown);
  });
}

/** The dashboard Dash with a slicer on Orders[Region] beside its pivot; `read_only` mounts a read-only grid. */
async function with_slicer(read_only = false) {
  const input = snapshot();
  const dash = input.sheets[1];
  if (dash === undefined) throw new Error("the fixture has a dashboard");
  dash.pivots = [by_region(0)];
  dash.dashboard = {
    items: [
      { id: "sales", box: { x: 0, y: 0, w: 6, h: 6 }, kind: "pivot", pivot: "on-dashboard" },
      {
        id: "region",
        box: { x: 6, y: 0, w: 3, h: 6 },
        kind: "slicer",
        field: { table: "orders", column: "region" },
      },
    ],
  };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, input, { readOnly: read_only });
  grids.push(grid);
  grid.setActiveSheet("dash");
  await dashboardShown();

  const press = (label: string) => {
    const button = [
      ...host.querySelectorAll<HTMLElement>(".sheetwrite-dashboard-slicer-value"),
    ].find((candidate) => candidate.textContent === label);
    if (button === undefined) throw new Error(`no slicer value ${label}`);
    button.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  };
  const body = () => dashboardPivotResult(grid, "dash", "on-dashboard")?.cells.slice(2);
  return { grid, press, body };
}

it("filters the dashboard pivot by a slicer as a saved change, and undo clears it", async () => {
  const { grid, press, body } = await with_slicer();
  expect(body()).toEqual(["East", 4, "West", 2, "Grand Total", 6]);

  press("West");
  expect(body()).toEqual(["West", 2, "Grand Total", 2]);
  expect(grid.store.getWorkbook().sheets[1]?.dashboard?.items[1]).toMatchObject({
    selected: ["West"],
  });
  // The saved pivot keeps its own definition.
  expect(grid.getPivots("dash")[0]?.filters).toBeUndefined();

  grid.undo();
  expect(body()).toEqual(["East", 4, "West", 2, "Grand Total", 6]);
});

it("builds the dashboard once for a slicer choice", async () => {
  const { press, body } = await with_slicer();
  const root = document.querySelector(".sheetwrite-dashboard");
  if (root === null) throw new Error("the dashboard is shown");
  const added: Node[] = [];
  const observer = new MutationObserver((records) => {
    for (const record of records) added.push(...record.addedNodes);
  });
  observer.observe(root, { childList: true });

  press("West");
  await Promise.resolve();
  observer.disconnect();

  const builds = added.filter(
    (node) => node instanceof Element && node.classList.contains("sheetwrite-dashboard-grid"),
  );
  expect(builds).toHaveLength(1);
  expect(body()).toEqual(["West", 2, "Grand Total", 2]);
  // The build in the page is the one that shows the choice.
  expect(builds[0]?.isConnected).toBe(true);
  const west = [...root.querySelectorAll(".sheetwrite-dashboard-slicer-value")].find(
    (button) => button.textContent === "West",
  );
  expect(west?.getAttribute("aria-pressed")).toBe("true");
});

it("filters only a read-only viewer's own view, without a document change", async () => {
  const { grid, press, body } = await with_slicer(true);

  press("East");
  expect(body()).toEqual(["East", 4, "Grand Total", 4]);
  expect(grid.store.getWorkbook().sheets[1]?.dashboard?.items[1]).not.toHaveProperty("selected");
});

it("dims the slicer values that no row has under the other slicers, or hides them", async () => {
  const input = snapshot();
  const dash = input.sheets[1];
  if (dash === undefined) throw new Error("the fixture has a dashboard");
  dash.pivots = [by_region(0)];
  const amount = {
    id: "amount",
    box: { x: 0, y: 0, w: 3, h: 6 },
    kind: "slicer" as const,
    field: { table: "orders", column: "amount" },
    selected: [2],
  };
  const region = {
    id: "region",
    box: { x: 3, y: 0, w: 3, h: 6 },
    kind: "slicer" as const,
    field: { table: "orders", column: "region" },
  };
  dash.dashboard = { items: [amount, region] };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, input);
  grids.push(grid);
  grid.setActiveSheet("dash");
  await dashboardShown();

  const region_values = () =>
    [
      ...host.querySelectorAll<HTMLElement>(
        '[data-item-id="region"] .sheetwrite-dashboard-slicer-value',
      ),
    ].map(
      (button) => `${button.textContent}${button.dataset.empty === undefined ? "" : " (no data)"}`,
    );

  // Only West has the amount 2.
  expect(region_values()).toEqual(["East (no data)", "West"]);

  // The item menu sets Excel's "Hide items with no data" as one saved change.
  const press = (target: Element | null | undefined) =>
    target?.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  press(host.querySelector('[aria-label="Region item actions"]'));
  press(
    [...host.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
      (entry) => entry.textContent === "Hide Items with No Data",
    ),
  );
  expect(region_values()).toEqual(["West"]);
  expect(grid.store.getWorkbook().sheets[1]?.dashboard?.items[1]).toMatchObject({
    itemsWithNoData: "hide",
  });
});

it("charts a dashboard pivot without its total, through the slicers, and one undo removes it", async () => {
  const { grid, press } = await with_slicer();
  const { insertPivotChart: insert_pivot_chart } =
    await import("../src/panels/panel-controller.js");

  expect(insert_pivot_chart(grid, { kind: "column" })).toBe(true);
  const chart = grid.getCharts("dash")[0];
  expect(chart).toMatchObject({ kind: "column", title: "By region", pivot: "on-dashboard" });
  const id = chart?.id ?? "";
  expect(grid.store.getWorkbook().sheets[1]?.dashboard?.items).toContainEqual(
    expect.objectContaining({ kind: "chart", chart: id }),
  );
  // As an Excel PivotChart: row items are categories, the value field is a series, no total.
  const points = () =>
    resolveChartView(grid.store, "dash", id)?.series.map((series) => [
      series.name,
      series.categories,
      series.values,
    ]);
  expect(points()).toEqual([["Sum of Amount", ["East", "West"], [4, 2]]]);

  press("West");
  expect(points()).toEqual([["Sum of Amount", ["West"], [2]]]);

  grid.undo();
  grid.undo();
  expect(grid.getCharts("dash")).toEqual([]);
  expect(grid.store.getWorkbook().sheets[1]?.dashboard?.items.map((item) => item.kind)).toEqual([
    "pivot",
    "slicer",
  ]);
});

it("shows a measure on a KPI card in the slicers' filter context", async () => {
  const input = snapshot();
  input.workbook.dataModel = {
    relationships: [],
    measures: [{ id: "twice", name: "Twice", table: "orders", formula: "=SUM(Orders[Amount])*2" }],
  };
  const dash = input.sheets[1];
  if (dash === undefined) throw new Error("the fixture has a dashboard");
  dash.pivots = [];
  dash.dashboard = {
    items: [
      {
        id: "region",
        box: { x: 0, y: 0, w: 3, h: 6 },
        kind: "slicer",
        field: { table: "orders", column: "region" },
      },
      {
        id: "total",
        box: { x: 3, y: 0, w: 3, h: 3 },
        kind: "kpi",
        measure: "twice",
        numberFormat: "#,##0.0",
      },
    ],
  };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, input);
  grids.push(grid);
  grid.setActiveSheet("dash");
  await dashboardShown();

  const card = () => host.querySelector(".sheetwrite-dashboard-kpi")?.textContent;

  // Twice the sum of Amount: 2 × (1 + 2 + 3).
  expect(card()).toBe("12.0");
  expect(host.querySelector('[data-item-id="total"]')?.getAttribute("aria-label")).toBe("Twice");

  // The Region slicer keeps West: 2 × 2.
  const west = [...host.querySelectorAll<HTMLElement>(".sheetwrite-dashboard-slicer-value")].find(
    (candidate) => candidate.textContent === "West",
  );
  west?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(card()).toBe("4.0");
});

it("passes each dashboard item's current values to the XLSX export", async () => {
  const { grid, press } = await with_slicer();
  press("West");
  const { insertPivotChart: insert_pivot_chart } =
    await import("../src/panels/panel-controller.js");
  insert_pivot_chart(grid, { kind: "column" });
  // A backend that keeps what core passes to it.
  let passed: readonly DashboardExport[] | undefined;
  setXlsxWorkbookBackend({
    name: "capture",
    async toXlsxWorkbook(_snapshot, _options, context) {
      passed = context?.dashboards;
      return new Uint8Array();
    },
    async fromXlsxWorkbook() {
      throw new Error("not used");
    },
  });
  try {
    await toXlsxWorkbook(grid);
  } finally {
    setXlsxWorkbookBackend(null);
  }

  const items = passed?.find((entry) => entry.sheet === "dash")?.items;
  expect(items?.find((item) => item.id === "sales")?.cells).toEqual([
    ["By region"],
    ["Row Labels", "Sum of Amount"],
    ["West", 2],
    ["Grand Total", 2],
  ]);
  expect(items?.find((item) => item.id === "region")?.cells).toEqual([["Region"], ["West"]]);
  const chart = items?.find((item) => item.chart !== undefined)?.chart;
  expect(chart?.series.map((series) => [series.categories, series.values])).toEqual([
    [["West"], [2]],
  ]);
});
