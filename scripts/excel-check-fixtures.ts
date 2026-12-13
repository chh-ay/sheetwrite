/**
 * Writes the input files of the Excel checks for a model pivot, external
 * links, measures, dashboards, multi-level category labels and pivot
 * calculations, and the unconfirmed fraction and Text format cases, to
 * test/fixtures/excel-checks/.
 * Sheetwrite writes each file, through the same export a user runs, with the
 * full engine, so model pivots, measures and dashboards hold their values.
 *
 *   bun run build && bun scripts/excel-check-fixtures.ts
 *
 * The steps and the expected results are in docs/contributing/excel-checks, one file per check.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

import { GlobalRegistrator } from "@happy-dom/global-registrator";

import type {
  PivotDefinition as Pivot,
  SnapshotCell,
  WorkbookSnapshot as Snapshot,
  WorkbookTable as Table,
} from "../packages/core/dist/index.js";
import type * as Core from "../packages/core/dist/index.js";
import type * as Testing from "../packages/core/dist/testing.js";

GlobalRegistrator.register();

// The XLSX add-on resolves `@sheetwrite/core` to the bundled build under Bun; load the same copy.
const BUNDLED_CORE: string = "../packages/core/dist/bundled/index.js";
const BUNDLED_TESTING: string = "../packages/core/dist/bundled/testing.js";
const core = (await import(BUNDLED_CORE)) as typeof Core;
const { xlsxAddon: xlsx_addon } = await import("../packages/xlsx/dist/index.js");

const OUT = resolve(import.meta.dir, "../test/fixtures/excel-checks");

/** Orders with a region and an amount: East 120 and 60, West 80 and 110, North 150 and 40, South 95. */
const ORDERS: Array<[string, number]> = [
  ["East", 120],
  ["West", 80],
  ["North", 150],
  ["East", 60],
  ["South", 95],
  ["West", 110],
  ["North", 40],
];

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

const formula = (row: number, col: number, source: string) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "formula" as const, src: source },
});

const columns = (count: number) =>
  Array.from({ length: count }, (_, index) => ({
    key: `c${index}`,
    header: String.fromCharCode(65 + index),
    width: 100,
    type: "text" as const,
  }));

const orders_table: Table = {
  id: "orders",
  name: "Orders",
  range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: ORDERS.length, col: 1 } },
  columns: [
    { id: "region", name: "Region" },
    { id: "amount", name: "Amount" },
  ],
  headerRow: true,
  totalsRow: false,
};

const orders_cells = {
  startRow: 0,
  startCol: 0,
  rowCount: ORDERS.length + 1,
  colCount: 2,
  cells: [
    literal(0, 0, "Region"),
    literal(0, 1, "Amount"),
    ...ORDERS.flatMap(([region, amount], index) => [
      literal(index + 1, 0, region),
      literal(index + 1, 1, amount),
    ]),
  ],
};

const MEASURES = [
  { id: "revenue", name: "Revenue", table: "orders", formula: "=SUM(Orders[Amount])" },
  {
    id: "share",
    name: "Share",
    table: "orders",
    formula: "=[Revenue]/CALCULATE([Revenue], ALL(Orders[Region]))",
  },
];

const model_pivot = (id: string, anchor_row: number, anchor_col: number): Pivot => ({
  id,
  name: "Revenue by region",
  source: {
    model: {
      table: "orders",
      fields: [
        { table: "orders", column: "region" },
        { table: "orders", column: "amount" },
      ],
    },
  },
  anchor: { row: anchor_row, col: anchor_col },
  rows: [0],
  columns: [],
  values: [
    { field: 1, aggregation: "SUM" },
    { measure: "revenue" },
    { measure: "share", numberFormat: "0%" },
  ],
});

/**
 * Check model-pivot: orders related to customers, and a model pivot at A8 with the
 * customers' regions by the sum of the order amounts.
 */
function related_model_workbook(): Snapshot {
  const orders: Array<[string, number]> = [
    ["c1", 10],
    ["c2", 20],
    ["c1", 5],
    ["c3", 7],
  ];
  const customers: Array<[string, string]> = [
    ["c1", "North"],
    ["c2", "South"],
    ["c3", "West"],
  ];
  const table = (
    id: string,
    name: string,
    col: number,
    rows: number,
    ids: [string, string][],
  ): Table => ({
    id,
    name,
    range: { sheet: "s", start: { row: 0, col }, end: { row: rows, col: col + 1 } },
    columns: ids.map(([column, header]) => ({ id: column, name: header })),
    headerRow: true,
    totalsRow: false,
  });
  return {
    schemaVersion: 1,
    workbook: {
      activeSheet: "s",
      dataModel: {
        relationships: [
          {
            id: "orders-customers",
            from: { table: "orders", column: "customer" },
            to: { table: "customers", column: "id" },
          },
        ],
      },
    },
    sheets: [
      {
        id: "s",
        name: "Data",
        order: 0,
        rowCount: 20,
        columns: columns(6),
        tables: [
          table("orders", "Orders", 0, orders.length, [
            ["customer", "Customer"],
            ["amount", "Amount"],
          ]),
          table("customers", "Customers", 3, customers.length, [
            ["id", "ID"],
            ["region", "Region"],
          ]),
        ],
        pivots: [
          {
            id: "by-region",
            name: "By region",
            source: {
              model: {
                table: "orders",
                fields: [
                  { table: "customers", column: "region" },
                  { table: "orders", column: "amount" },
                ],
              },
            },
            anchor: { row: 7, col: 0 },
            rows: [0],
            columns: [],
            values: [{ field: 1, aggregation: "SUM" }],
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: orders.length + 1,
            colCount: 5,
            cells: [
              literal(0, 0, "Customer"),
              literal(0, 1, "Amount"),
              literal(0, 3, "ID"),
              literal(0, 4, "Region"),
              ...orders.flatMap(([customer, amount], index) => [
                literal(index + 1, 0, customer),
                literal(index + 1, 1, amount),
              ]),
              ...customers.flatMap(([id, region], index) => [
                literal(index + 1, 3, id),
                literal(index + 1, 4, region),
              ]),
            ],
          },
        ],
      },
    ],
  };
}

/** Check external-links: a link with saved values, and a formula that names a book without a link. */
function links_workbook(): Snapshot {
  return {
    schemaVersion: 1,
    workbook: {
      activeSheet: "report",
      externalLinks: [
        {
          book: "Budget.xlsx",
          target: "Budget.xlsx",
          sheets: [
            {
              name: "Annual",
              cells: [
                { row: 9, col: 2, value: 1200 },
                { row: 10, col: 2, value: 300 },
              ],
            },
          ],
        },
      ],
    },
    sheets: [
      {
        id: "report",
        name: "Report",
        order: 0,
        rowCount: 10,
        columns: columns(2),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 2,
            cells: [
              literal(0, 0, "Budget C10"),
              formula(0, 1, "=[Budget.xlsx]Annual!C10"),
              literal(1, 0, "Budget C10 + C11"),
              formula(1, 1, "=SUM([Budget.xlsx]Annual!C10:C11)"),
              literal(2, 0, "Twice C10"),
              formula(2, 1, "=[Budget.xlsx]Annual!C10*2"),
              literal(3, 0, "Prices B2"),
              formula(3, 1, "=[Prices.xlsx]List!B2"),
            ],
          },
        ],
      },
    ],
  };
}

/** The linked workbook of check external-links, with values that differ from the saved ones. */
function budget_workbook(): Snapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "annual" },
    sheets: [
      {
        id: "annual",
        name: "Annual",
        order: 0,
        rowCount: 12,
        columns: columns(3),
        cells: [
          {
            startRow: 9,
            startCol: 2,
            rowCount: 2,
            colCount: 1,
            cells: [literal(0, 0, 1500), literal(1, 0, 500)],
          },
        ],
      },
    ],
  };
}

/** Checks measures-pivot and measures-model: the data sheet with the orders, a model pivot with measures, or none. */
function measures_workbook(with_pivot: boolean): Snapshot {
  return {
    schemaVersion: 1,
    workbook: {
      activeSheet: "data",
      dataModel: { relationships: [], measures: MEASURES },
    },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 20,
        columns: columns(8),
        tables: [orders_table],
        ...(with_pivot ? { pivots: [model_pivot("by-region", 0, 3)] } : {}),
        cells: [orders_cells],
      },
    ],
  };
}

/**
 * Check dashboard: a dashboard with a model pivot, a region slicer that keeps three
 * regions, a KPI card and a PivotChart of the Revenue measure.
 */
function dashboard_workbook(): Snapshot {
  const measures = measures_workbook(false);
  return {
    ...measures,
    sheets: [
      ...measures.sheets,
      {
        id: "dash",
        name: "Dashboard",
        order: 1,
        kind: "dashboard",
        rowCount: 0,
        columns: [],
        cells: [],
        dashboard: {
          items: [
            { id: "sales", box: { x: 0, y: 0, w: 5, h: 7 }, kind: "pivot", pivot: "by-region" },
            {
              id: "region",
              box: { x: 5, y: 0, w: 2, h: 7 },
              kind: "slicer",
              field: { table: "orders", column: "region" },
              selected: ["East", "North", "West"],
            },
            { id: "kpi", box: { x: 7, y: 0, w: 3, h: 2 }, kind: "kpi", measure: "revenue" },
            { id: "chart-item", box: { x: 0, y: 7, w: 7, h: 9 }, kind: "chart", chart: "chart" },
          ],
        },
        pivots: [model_pivot("by-region", 0, 0)],
        charts: [
          {
            id: "chart",
            kind: "column",
            title: "Revenue by region",
            anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 480, height: 288 },
            series: [],
            pivot: "by-region",
            pivotValues: [1],
          },
        ],
      },
    ],
  };
}

/**
 * Check chart-levels: charts with two category levels. On Sales, a column chart and a
 * bar chart with Multi-level Category Labels cleared over A2:B5, with blank
 * cells where a region continues. On Report, a pivot of the Orders table by
 * region, then segment, in compact layout with subtotals, and a column chart
 * over it.
 */
function chart_levels_workbook(): Snapshot {
  const sales = [
    ["East", "Retail", 10],
    [null, "Online", 7],
    ["West", "Retail", 4],
    [null, "Online", 11],
  ] as const;
  const orders = [
    ["East", "Retail", 10],
    ["East", "Online", 7],
    ["West", "Retail", 4],
    ["West", "Online", 11],
    ["North", "Retail", 6],
  ] as const;
  const range = (sheet: string, r0: number, c0: number, r1: number, c1: number) => ({
    sheet,
    start: { row: r0, col: c0 },
    end: { row: r1, col: c1 },
  });
  const chart = (id: string, kind: "column" | "bar", row: number) => ({
    id,
    kind,
    title: kind === "column" ? "Amount by region and segment" : "One row of labels",
    anchor: { row, col: 4, offsetX: 0, offsetY: 0, width: 480, height: 288 },
    series: [
      {
        nameRange: range("sales", 0, 2, 0, 2),
        values: range("sales", 1, 2, 4, 2),
        categories: range("sales", 1, 0, 4, 1),
      },
    ],
  });
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "sales" },
    sheets: [
      {
        id: "sales",
        name: "Sales",
        order: 0,
        rowCount: 40,
        columns: columns(12),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: sales.length + 1,
            colCount: 3,
            cells: [
              literal(0, 0, "Region"),
              literal(0, 1, "Segment"),
              literal(0, 2, "Amount"),
              ...sales.flatMap((row, index) =>
                row.flatMap((value, col) =>
                  value === null ? [] : [literal(index + 1, col, value)],
                ),
              ),
            ],
          },
        ],
        charts: [
          chart("levels", "column", 0),
          { ...chart("one-row", "bar", 16), axes: { multiLevelLabels: false } },
        ],
      },
      {
        id: "orders",
        name: "Orders",
        order: 1,
        rowCount: 20,
        columns: columns(3),
        tables: [
          {
            id: "orders-table",
            name: "Orders",
            range: range("orders", 0, 0, orders.length, 2),
            columns: [
              { id: "region", name: "Region" },
              { id: "segment", name: "Segment" },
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
            rowCount: orders.length + 1,
            colCount: 3,
            cells: [
              literal(0, 0, "Region"),
              literal(0, 1, "Segment"),
              literal(0, 2, "Amount"),
              ...orders.flatMap((row, index) =>
                row.map((value, col) => literal(index + 1, col, value)),
              ),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 2,
        rowCount: 40,
        columns: columns(12),
        cells: [],
        pivots: [
          {
            id: "by-segment",
            name: "Sales by segment",
            source: { table: "orders-table" },
            anchor: { row: 0, col: 0 },
            rows: [0, 1],
            columns: [],
            values: [{ field: 2, aggregation: "SUM" }],
          },
        ],
        charts: [
          {
            id: "pivot-chart",
            kind: "column",
            title: "Sales by segment",
            anchor: { row: 0, col: 4, offsetX: 0, offsetY: 0, width: 480, height: 288 },
            series: [],
            pivot: "by-segment",
          },
        ],
      },
      {
        id: "board",
        name: "Board",
        order: 3,
        kind: "dashboard",
        rowCount: 0,
        columns: [],
        cells: [],
        dashboard: {
          items: [
            { id: "chart-item", box: { x: 0, y: 0, w: 6, h: 12 }, kind: "chart", chart: "chart" },
          ],
        },
        pivots: [
          {
            id: "board-pivot",
            name: "Board sales",
            source: { table: "orders-table" },
            anchor: { row: 0, col: 0 },
            rows: [0, 1],
            columns: [],
            values: [{ field: 2, aggregation: "SUM" }],
          },
        ],
        charts: [
          {
            id: "chart",
            kind: "column",
            title: "Board sales",
            anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 480, height: 288 },
            series: [],
            pivot: "board-pivot",
          },
        ],
      },
    ],
  };
}

/**
 * Check pivot-xlsx-calculations: PivotTables with Excel's grouped fields,
 * Show Values As, a calculated field and sorts by value, as Sheetwrite
 * writes them natively.
 */
function pivot_calculations_workbook(): Snapshot {
  const sales: Array<[number, string, number]> = [
    [46027, "East", 3],
    [46063, "West", 5],
    [46101, "East", 2],
    [46572, "North", 7],
    [46721, "West", 4],
  ];
  const group = core.PIVOT_GROUP_FIELD_BASE;
  const pivot = (
    id: string,
    name: string,
    row: number,
    col: number,
    rest: Partial<Pivot>,
  ): Pivot => ({
    id,
    name,
    source: {
      range: { sheet: "sales", start: { row: 0, col: 0 }, end: { row: sales.length, col: 2 } },
    },
    anchor: { row, col },
    rows: [1],
    columns: [],
    values: [{ field: 2, aggregation: "SUM" }],
    ...rest,
  });
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "sales",
        name: "Sales",
        order: 0,
        rowCount: sales.length + 1,
        columns: columns(3),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: sales.length + 1,
            colCount: 3,
            cells: [
              literal(0, 0, "Date"),
              literal(0, 1, "Region"),
              literal(0, 2, "Units"),
              ...sales.flatMap(([date, region, units], index) => [
                { ...literal(index + 1, 0, date), style: { numberFormat: "m/d/yyyy" } },
                literal(index + 1, 1, region),
                literal(index + 1, 2, units),
              ]),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 70,
        columns: columns(14),
        cells: [],
        pivots: [
          pivot("months", "Months and years", 2, 0, {
            rows: [group + 1, group],
            groups: [
              { field: 0, name: "Date", dates: { by: "months" } },
              { field: 0, dates: { by: "years" } },
            ],
          }),
          pivot("coasts", "Coasts and ranges", 2, 7, {
            rows: [group],
            columns: [group + 1],
            groups: [
              { field: 1, items: [{ name: "Coasts", items: ["East", "West"] }] },
              { field: 2, name: "Units range", numbers: { by: 2, start: 0, end: 8 } },
            ],
          }),
          pivot("shares", "Show Values As", 24, 0, {
            values: [
              { field: 2, aggregation: "SUM" },
              {
                field: 2,
                aggregation: "SUM",
                name: "Difference from West",
                showValuesAs: {
                  calculation: "differenceFrom",
                  baseField: 1,
                  baseItem: { item: "West" },
                },
              },
              {
                field: 2,
                aggregation: "SUM",
                name: "% of previous",
                showValuesAs: { calculation: "percentOf", baseField: 1, baseItem: "previous" },
              },
              {
                field: 2,
                aggregation: "SUM",
                name: "Rank",
                showValuesAs: { calculation: "rankLargestToSmallest", baseField: 1 },
              },
              {
                field: 2,
                aggregation: "SUM",
                name: "% of parent row",
                showValuesAs: { calculation: "percentOfParentRowTotal" },
              },
            ],
          }),
          pivot("calculated", "Calculated field", 24, 7, {
            calculatedFields: [{ name: "Double units", formula: "=Units * 2" }],
            values: [
              { field: 2, aggregation: "SUM" },
              {
                field: core.PIVOT_CALCULATED_FIELD_BASE,
                aggregation: "SUM",
                name: "Sum of Double units",
              },
            ],
          }),
          pivot("sorted", "Sorted by value", 46, 0, {
            columns: [group],
            groups: [{ field: 0, dates: { by: "years" } }],
            sort: [
              { axis: "rows", field: 1, descending: true, byValue: { value: 0, column: [2027] } },
            ],
          }),
          pivot("dates", "Dates and months", 46, 7, {
            rows: [group, 0],
            groups: [{ field: 0, dates: { by: "months" } }],
          }),
        ],
      },
    ],
  };
}

/**
 * Check chart-format: on Sales, a column, a line and a pie chart over A1:C5
 * with a palette, data labels, chart and plot area fills and borders, axis
 * bounds, units, number formats and gridlines, and series fills, lines and
 * markers.
 */
function chart_format_workbook(): Snapshot {
  const sales = [
    ["Q1", 12, 18],
    ["Q2", 27, 22],
    ["Q3", 35, 30],
    ["Q4", 41, 26],
  ] as const;
  const range = (r0: number, c0: number, r1: number, c1: number) => ({
    sheet: "sales",
    start: { row: r0, col: c0 },
    end: { row: r1, col: c1 },
  });
  const anchor = (row: number) => ({
    row,
    col: 4,
    offsetX: 0,
    offsetY: 0,
    width: 480,
    height: 288,
  });
  const series = (col: number) => ({
    nameRange: range(0, col, 0, col),
    values: range(1, col, 4, col),
    categories: range(1, 0, 4, 0),
  });
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "sales" },
    sheets: [
      {
        id: "sales",
        name: "Sales",
        order: 0,
        rowCount: 60,
        columns: columns(12),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: sales.length + 1,
            colCount: 3,
            cells: [
              literal(0, 0, "Quarter"),
              literal(0, 1, "North"),
              literal(0, 2, "South"),
              ...sales.flatMap((row, index) =>
                row.map((value, col) => literal(index + 1, col, value)),
              ),
            ],
          },
        ],
        charts: [
          {
            id: "columns",
            kind: "column",
            title: "Formatted columns",
            anchor: anchor(0),
            colors: "colorful3",
            style: 201,
            legacyStyle: 2,
            dataLabels: { value: true, position: "outsideEnd", numberFormat: "0.0" },
            chartArea: { fill: "#f2f2f2", line: { color: "accent2", width: 0.75, dash: "dash" } },
            plotArea: { fill: "none" },
            axes: {
              x: { majorGridlines: true },
              y: { min: 0, max: 50, majorUnit: 10, numberFormat: "#,##0", minorGridlines: true },
            },
            series: [
              { ...series(1), fill: "#1f6fd1", line: { color: "#c2410c", width: 1.5 } },
              series(2),
            ],
          },
          {
            id: "lines",
            kind: "line",
            title: "Formatted lines",
            anchor: anchor(16),
            colors: "monochromatic2",
            dataLabels: { value: true, position: "above" },
            axes: { y: { majorGridlines: false } },
            series: [
              {
                ...series(1),
                line: { color: "#c2410c", width: 2.25, dash: "roundDot" },
                marker: { symbol: "diamond", size: 7 },
              },
              {
                ...series(2),
                marker: { symbol: "none" },
                dataLabels: { seriesName: true, position: "right" },
              },
            ],
          },
          {
            id: "pie",
            kind: "pie",
            title: "Formatted pie",
            anchor: anchor(32),
            colors: "monochromatic9",
            legend: "none",
            dataLabels: { category: true, percent: true, position: "bestFit" },
            series: [series(1)],
          },
        ],
      },
    ],
  };
}

/**
 * Check fraction-text-formats: the shared number format cases only Excel
 * settles, those no Excel capture has confirmed and those Excel 365
 * confirmed. Each row holds a value shown with its code, the code, Excel's
 * `TEXT(value, code)` in brackets, Sheetwrite's text in brackets, and whether
 * the two are the same.
 */
function number_format_workbook(): Snapshot {
  const fixture = JSON.parse(
    readFileSync(resolve(import.meta.dir, "../test/fixtures/number-format-cases.json"), "utf8"),
  ) as { cases: [value: number, code: string, shown: string, note: string][] };
  const checked = fixture.cases.filter(([, , , note]) => /^(unsure|Excel 365): /.test(note));
  const headers = ["Value", "Format code", "Excel TEXT", "Sheetwrite", "Same?", "Note"];
  const cells: SnapshotCell[] = headers.map((header, col) => literal(0, col, header));
  checked.forEach(([value, code, shown, note], index) => {
    const row = index + 1;
    cells.push(
      { ...literal(row, 0, value), style: { numberFormat: code } },
      literal(row, 1, code),
      formula(row, 2, `="["&TEXT(A${row + 1},B${row + 1})&"]"`),
      literal(row, 3, `[${shown}]`),
      formula(row, 4, `=EXACT(C${row + 1},D${row + 1})`),
      literal(row, 5, note),
    );
  });
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "cases" },
    sheets: [
      {
        id: "cases",
        name: "Cases",
        order: 0,
        rowCount: checked.length + 1,
        columns: columns(headers.length).map((column, index) => ({
          ...column,
          width: [120, 110, 150, 150, 60, 420][index]!,
        })),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: checked.length + 1,
            colCount: headers.length,
            cells,
          },
        ],
      },
    ],
  };
}

const warnings: Record<string, string[]> = {};

/** Export `snapshot` through a grid, as **File › Export XLSX** does. */
async function export_through_grid(name: string, snapshot: Snapshot): Promise<void> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = core.createGridFromSnapshot(host, snapshot);
  try {
    const messages: string[] = [];
    const bytes = await core.toXlsxWorkbook(grid, {
      onWarning: (warning) => messages.push(warning.message),
    });
    writeFileSync(resolve(OUT, name), bytes);
    warnings[name] = messages;
  } finally {
    grid.destroy();
    host.remove();
  }
}

await core.initSheetwrite({ addons: [xlsx_addon()] });
const { installCanvasTestStubs: install_canvas_test_stubs } = (await import(
  BUNDLED_TESTING
)) as typeof Testing;
const restore_canvas = install_canvas_test_stubs();

await export_through_grid("model-sheetwrite-export.xlsx", related_model_workbook());
await export_through_grid("links-sheetwrite-export.xlsx", links_workbook());
await export_through_grid("Budget.xlsx", budget_workbook());
await export_through_grid("measures-model-pivot.xlsx", measures_workbook(true));
await export_through_grid("measures-only-model.xlsx", measures_workbook(false));
await export_through_grid("dashboard-sheetwrite-export.xlsx", dashboard_workbook());
await export_through_grid("chart-levels-sheetwrite-export.xlsx", chart_levels_workbook());
await export_through_grid("chart-format-sheetwrite-export.xlsx", chart_format_workbook());
await export_through_grid(
  "pivot-xlsx-calculations-sheetwrite-export.xlsx",
  pivot_calculations_workbook(),
);
await export_through_grid("number-format-unsure.xlsx", number_format_workbook());

restore_canvas();
console.log(JSON.stringify(warnings, null, 2));
