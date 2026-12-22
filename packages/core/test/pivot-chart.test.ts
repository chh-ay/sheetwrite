import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { setChartRendererFactory } from "../src/chart-backend.js";
import {
  type ChartDefinition,
  type ChartSeriesView,
  type ChartView,
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  resolveChartView,
  subscribeChartChanges,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "../src/index.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { pivotsAddon } from "../src/pivots.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { setXlsxWorkbookBackend } from "../src/xlsx-slots.js";
import { snapshotLiteral } from "./fixtures.js";

const RIBBON_MODULE = "../src/ribbon/ribbon.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [pivotsAddon()] });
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
  setChartRendererFactory(null);
});

/** Source fields of the Orders table. */
const REGION = 0;
const SEGMENT = 1;
const QUARTER = 2;
const AMOUNT = 3;

/** Orders: region, segment, quarter and amount. */
const ORDERS: readonly (readonly [string, string, string, number])[] = [
  ["East", "Retail", "Q1", 10],
  ["East", "Retail", "Q2", 5],
  ["East", "Online", "Q1", 7],
  ["West", "Retail", "Q2", 4],
  ["West", "Online", "Q1", 3],
  ["West", "Online", "Q2", 8],
  ["North", "Retail", "Q1", 6],
];
type Order = (typeof ORDERS)[number];

/** Sales by region, then segment, on Report at B2. */
function sales_pivot(changes: Partial<PivotDefinition> = {}): PivotDefinition {
  return {
    id: "sales",
    name: "Sales",
    source: { table: "orders" },
    anchor: { row: 1, col: 1 },
    rows: [REGION, SEGMENT],
    columns: [],
    values: [{ field: AMOUNT, aggregation: "SUM" }],
    ...changes,
  };
}

const CHART: ChartDefinition = {
  id: "chart1",
  kind: "column",
  anchor: { row: 1, col: 8, offsetX: 0, offsetY: 0, width: 400, height: 300 },
  series: [],
  pivot: "sales",
};

/** Orders on Data, and Report with `pivot` and a column chart over it. */
function snapshot(pivot: PivotDefinition): WorkbookSnapshot {
  const columns = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 80,
      type: "text" as const,
    }));
  const headers = ["Region", "Segment", "Quarter", "Amount"];
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 20,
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
            columns: headers.map((name) => ({ id: name.toLowerCase(), name })),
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
              ...headers.map((header, col) => snapshotLiteral(0, col, header)),
              ...ORDERS.flatMap((order, row) =>
                order.map((value, col) => snapshotLiteral(row + 1, col, value)),
              ),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 40,
        columns: columns(16),
        pivots: [pivot],
        charts: [CHART],
        cells: [],
      },
    ],
  };
}

function mount(pivot: PivotDefinition = sales_pivot(), workbook = snapshot(pivot)): Grid {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, workbook);
  grids.push(grid);
  return grid;
}

/** "Region / Segment" of each leaf item of `orders`, in the pivot's label order. */
function leaf_labels(orders: readonly Order[]): string[] {
  return [...new Set(orders.map(([region, segment]) => `${region} / ${segment}`))].sort();
}

/** The sum of the amounts of `orders` for each leaf item; null where it has none. */
function leaf_sums(orders: readonly Order[], labels: readonly string[]): (number | null)[] {
  return labels.map((label) => {
    const matching = orders.filter(([region, segment]) => `${region} / ${segment}` === label);
    return matching.length === 0 ? null : matching.reduce((sum, order) => sum + order[AMOUNT], 0);
  });
}

/**
 * The chart's view once the pivot views are computed. The first resolve
 * loads them, and a change event names the chart when they are ready.
 */
async function loaded_view(grid: Grid, sheet = "report"): Promise<ChartView | null> {
  const { promise: ready, resolve } = Promise.withResolvers<void>();
  const stop = subscribeChartChanges(grid.store, (event) => {
    if (!event.charts.some((chart) => chart.sheet === sheet && chart.id === CHART.id)) return;
    stop();
    resolve();
  });
  resolveChartView(grid.store, sheet, CHART.id);
  await ready;
  return view(grid, sheet);
}

/** The chart's view now. */
function view(grid: Grid, sheet = "report"): ChartView | null {
  return resolveChartView(grid.store, sheet, CHART.id);
}

/**
 * The item of each category of `series`: its levels from the outside in,
 * each outer label carried down to the rest of its group.
 */
function category_items(series: ChartSeriesView): string[] {
  const carried = series.categoryLevels.map(() => "");
  return series.categories.map((category, index) => {
    series.categoryLevels.forEach((level, depth) => {
      const label = level.labels[index];
      if (label !== null && label !== undefined) carried[depth] = String(label);
    });
    return [...carried, String(category)].join(" / ");
  });
}

/** Each series as the items of its categories and its values. */
function points(chart_view: ChartView | null) {
  return chart_view?.series.map((series) => [category_items(series), series.values]);
}

describe("a chart over a worksheet pivot", () => {
  const labels = leaf_labels(ORDERS);
  const sums = leaf_sums(ORDERS, labels);

  for (const layout of ["compact", "tabular"] as const) {
    for (const subtotals of [true, false]) {
      it(`plots only the leaf items of a ${layout} pivot, subtotals ${subtotals ? "on" : "off"}`, async () => {
        const grid = mount(sales_pivot({ layout, subtotals }));

        expect(points(await loaded_view(grid))).toEqual([[labels, sums]]);
        // The pivot on the sheet keeps its totals; the chart never plots them.
        expect(grid.getPivotResult("report", "sales")?.cells).toContain("Grand Total");
      });
    }
  }

  it("fills the category levels from the row fields: the outer item once at the start of its group", async () => {
    const grid = mount(sales_pivot({ layout: "tabular" }));
    const [series] = (await loaded_view(grid))?.series ?? [];

    expect(series?.categories).toEqual(["Online", "Retail", "Retail", "Online", "Retail"]);
    expect(series?.categoryLevels.map((level) => level.labels)).toEqual([
      ["East", null, "North", "West", null],
    ]);
  });

  it("plots one series per column item, with gaps where a leaf item has no value", async () => {
    const grid = mount(sales_pivot({ columns: [QUARTER] }));
    const chart_view = await loaded_view(grid);

    const quarters = ["Q1", "Q2"];
    // Each series is named by its column item alone: with one value field,
    // Excel's legend lists the legend field's items without the value caption.
    expect(chart_view?.series.map((series) => series.name)).toEqual(quarters);
    expect(points(chart_view)).toEqual(
      quarters.map((quarter) => [
        labels,
        leaf_sums(
          ORDERS.filter((order) => order[QUARTER] === quarter),
          labels,
        ),
      ]),
    );
  });

  it("formats its values as the pivot shows them: a Show Values As share as a percentage", async () => {
    const grid = mount(
      sales_pivot({
        columns: [QUARTER],
        values: [
          {
            field: AMOUNT,
            aggregation: "SUM",
            showValuesAs: { calculation: "percentOfColumnTotal" },
          },
        ],
      }),
    );
    const chart_view = await loaded_view(grid);

    // The value axis takes the first series' format, as Excel's "Linked to source" axis does.
    expect(chart_view?.series.map((series) => [...new Set(series.numberFormats)])).toEqual([
      ["0.00%"],
      ["0.00%"],
    ]);
  });

  it("plots only the chosen value fields", async () => {
    const grid = mount(
      sales_pivot({
        values: [
          { field: AMOUNT, aggregation: "SUM" },
          { field: AMOUNT, aggregation: "COUNT" },
        ],
      }),
    );
    await loaded_view(grid);
    expect(grid.setChart({ ...CHART, pivotValues: [1] }, "report").status).toBe("applied");

    const counts = labels.map(
      (label) => ORDERS.filter(([region, segment]) => `${region} / ${segment}` === label).length,
    );
    expect(points(view(grid))).toEqual([[labels, counts]]);
  });

  it("follows a filter change and a source edit, and keeps no values of its own", async () => {
    const grid = mount();
    await loaded_view(grid);

    const kept = ORDERS.filter(([region]) => region !== "North");
    const filtered = sales_pivot({ filters: [{ field: REGION, values: ["East", "West"] }] });
    expect(grid.setPivot(filtered, "report").status).toBe("applied");
    expect(points(view(grid))).toEqual([[leaf_labels(kept), leaf_sums(kept, leaf_labels(kept))]]);

    // Data row 2 is East, Retail, Q2: its amount goes from 5 to 50.
    grid.store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "data", row: 2, col: 3 },
          value: { kind: "literal", value: 50 },
        },
      ],
    });
    const edited = kept.map((order, index): Order =>
      index === 1 ? [order[0], order[1], order[2], 50] : order,
    );
    expect(points(view(grid))).toEqual([
      [leaf_labels(edited), leaf_sums(edited, leaf_labels(edited))],
    ]);

    const report = grid.store.getWorkbook().sheets.find((sheet) => sheet.id === "report");
    expect(report?.charts).toEqual([CHART]);
    expect(report?.pivots?.map((pivot) => pivot.id)).toEqual(["sales"]);
  });

  it("draws a series in its own format wherever its item goes", async () => {
    const by_quarter = { rows: [REGION], columns: [QUARTER] };
    const workbook = snapshot(sales_pivot(by_quarter));
    const report = workbook.sheets[1];
    if (report === undefined) throw new Error("two sheets expected");
    const second = { items: ["Q2"], value: 0, fill: "#ff0000", kind: "line" } as const;
    report.charts = [{ ...CHART, pivotSeries: [{ ...second, items: ["Q2"] }] }];
    const grid = mount(undefined, workbook);
    const drawn = () => {
      const shown = view(grid);
      return shown?.series.map(({ name }, index) => {
        const { fill, kind } = shown.chart.series[index] ?? {};
        return { name, fill, kind };
      });
    };
    const automatic = { fill: undefined, kind: undefined };
    const own = { fill: second.fill, kind: second.kind };

    await loaded_view(grid);
    expect(drawn()).toEqual([
      { name: "Q1", ...automatic },
      { name: "Q2", ...own },
    ]);

    const sorted = { sort: [{ axis: "columns" as const, field: QUARTER, descending: true }] };
    grid.setPivot(sales_pivot({ ...by_quarter, ...sorted }), "report");
    expect(drawn()).toEqual([
      { name: "Q2", ...own },
      { name: "Q1", ...automatic },
    ]);

    // Hidden, then shown again: the format waits for its item.
    const without = { filters: [{ field: QUARTER, values: ["Q1"] }] };
    grid.setPivot(sales_pivot({ ...by_quarter, ...without }), "report");
    expect(drawn()).toEqual([{ name: "Q1", ...automatic }]);
    grid.setPivot(sales_pivot(by_quarter), "report");
    expect(drawn()?.[1]).toEqual({ name: "Q2", ...own });
  });

  it("shows a pivot on another sheet, and follows its filter and its source", async () => {
    const workbook = snapshot(sales_pivot());
    const [data, report] = workbook.sheets;
    if (data === undefined || report === undefined) throw new Error("two sheets expected");
    const { pivots: _, ...plain } = report;
    const charts = { ...plain, id: "charts", name: "Charts", order: 1, charts: [CHART] };
    // Before the pivot's own sheet, so nothing depends on the order of the sheets.
    const grid = mount(undefined, {
      ...workbook,
      sheets: [data, charts, { ...report, order: 2, charts: [] }],
    });
    const labels = leaf_labels(ORDERS);
    expect(points(await loaded_view(grid, "charts"))).toEqual([
      [labels, leaf_sums(ORDERS, labels)],
    ]);

    const kept = ORDERS.filter(([region]) => region !== "North");
    const filtered = sales_pivot({ filters: [{ field: REGION, values: ["East", "West"] }] });
    expect(grid.setPivot(filtered, "report").status).toBe("applied");
    const kept_points = [[leaf_labels(kept), leaf_sums(kept, leaf_labels(kept))]];
    expect(points(view(grid, "charts"))).toEqual(kept_points);

    // A row above the source moves its range, which the chart's copy of the pivot reads.
    const moved = grid.store.applyTransaction({
      patches: [{ op: "addRows", sheet: "data", at: 0, count: 1 }],
    });
    expect(moved.status).toBe("applied");
    expect(points(view(grid, "charts"))).toEqual(kept_points);

    grid.store.applyTransaction({ patches: [{ op: "removePivot", sheet: "report", id: "sales" }] });
    expect(points(view(grid, "charts"))).toEqual([]);
  });

  it("plots a measure as the pivot computes it for each item", async () => {
    const input = snapshot(
      sales_pivot({
        source: {
          model: {
            table: "orders",
            fields: [
              { table: "orders", column: "region" },
              { table: "orders", column: "amount" },
            ],
          },
        },
        rows: [0],
        values: [{ measure: "twice" }],
      }),
    );
    input.workbook.dataModel = {
      relationships: [],
      measures: [
        { id: "twice", name: "Twice", table: "orders", formula: "=SUM(Orders[Amount])*2" },
      ],
    };
    const host = document.createElement("div");
    document.body.appendChild(host);
    const grid = createGridFromSnapshot(host, input);
    grids.push(grid);

    const regions = [...new Set(ORDERS.map(([region]) => region))].sort();
    const twice = regions.map((region) => {
      const orders = ORDERS.filter((order) => order[REGION] === region);
      return 2 * orders.reduce((sum, order) => sum + order[AMOUNT], 0);
    });
    expect(points(await loaded_view(grid))).toEqual([[regions, twice]]);
  });

  it("passes the chart's view to the XLSX export", async () => {
    const grid = mount();
    let passed: ReadonlyMap<string, ReadonlyMap<string, ChartView>> | undefined;
    setXlsxWorkbookBackend({
      name: "capture",
      async toXlsxWorkbook(_snapshot, _options, context) {
        passed = context?.pivotCharts;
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

    expect(points(passed?.get("report")?.get(CHART.id) ?? null)).toEqual([[labels, sums]]);
  });
});

describe("Insert › Charts › PivotChart on a worksheet", () => {
  it("shows with the active cell in a pivot and inserts a chart over that pivot", async () => {
    // The charts add-on's renderer, which PivotChart comes with; one that draws nothing.
    setChartRendererFactory(() => ({
      mount: () => ({ resize: () => {}, dispose: () => {} }),
      dispose: () => {},
    }));
    const host = document.createElement("div");
    Object.defineProperties(host, { clientWidth: { value: 1400 }, clientHeight: { value: 500 } });
    document.body.appendChild(host);
    const input = snapshot(sales_pivot());
    const report = input.sheets[1];
    if (report === undefined) throw new Error("the fixture has a report sheet");
    report.charts = [];
    const grid = createGridFromSnapshot(host, input, { config: { ribbon: true } });
    grids.push(grid);
    // Await the ribbon's lazy mount, which loads its own chunk.
    await import(RIBBON_MODULE);

    const insert_tab = [...host.querySelectorAll<HTMLElement>('[role="tab"]')].find(
      (tab) => tab.textContent === "Insert",
    );
    insert_tab?.click();
    /** The face of the PivotChart command while the ribbon shows it; hidden commands stay in the DOM. */
    const pivot_chart_button = (): HTMLButtonElement | null => {
      const command = host.querySelector<HTMLElement>(
        '.sheetwrite-ribbon [data-command="pivotChart"]',
      );
      for (let node = command; node !== null; node = node.parentElement) {
        if (node.hidden) return null;
      }
      return command?.querySelector("button") ?? null;
    };

    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 0, col: 0 } });
    expect(pivot_chart_button()).toBeNull();

    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 3, col: 2 } });
    const button = pivot_chart_button();
    expect(button).not.toBeNull();
    button?.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
    await loadPanels(grid);
    await Promise.resolve();

    const inserted = grid.getCharts("report");
    expect(inserted).toMatchObject([{ kind: "column", pivot: "sales", series: [] }]);
    // The chart floats right of the pivot's output.
    const output = grid.getPivotResult("report", "sales");
    expect(inserted[0]?.anchor.col).toBe((output?.anchor.col ?? 0) + (output?.cols ?? 0));
  });

  // Excel charts the PivotTable that holds the active cell; a selection whose
  // active cell is outside every pivot charts its cells.
  const report_range = (start_row: number, start_col: number) => ({
    sheet: "report",
    start: { row: start_row, col: start_col },
    end: { row: 4, col: 2 },
  });
  for (const { name, selection, pivot } of [
    {
      name: "a range inside the pivot",
      selection: { kind: "range" as const, range: report_range(2, 1) },
      pivot: "sales",
    },
    {
      name: "a range that starts outside the pivot, active cell inside",
      selection: {
        kind: "range" as const,
        range: report_range(0, 0),
        active: { sheet: "report", row: 2, col: 1 },
      },
      pivot: "sales",
    },
    {
      name: "a range that reaches into the pivot, active cell outside",
      selection: { kind: "range" as const, range: report_range(0, 0) },
      pivot: undefined,
    },
  ]) {
    it(`Insert › Chart over ${name} charts ${pivot === undefined ? "the cells" : "the pivot"}, as Excel does`, async () => {
      const input = snapshot(sales_pivot());
      const report = input.sheets[1];
      if (report === undefined) throw new Error("the fixture has a report sheet");
      report.charts = [];
      const host = document.createElement("div");
      document.body.appendChild(host);
      const grid = createGridFromSnapshot(host, input);
      grids.push(grid);

      grid.setSelection(selection);
      expect((await loadPanels(grid)).insertChart(grid, { kind: "line" })).toBe(true);

      const [chart] = grid.getCharts("report");
      expect(chart?.kind).toBe("line");
      expect(chart?.pivot).toBe(pivot);
    });
  }
});
