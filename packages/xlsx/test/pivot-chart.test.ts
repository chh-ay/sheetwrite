import { beforeAll, expect, it } from "bun:test";

import {
  type ChartDefinition,
  type ChartPivotSeries,
  type ChartView,
  fromXlsxWorkbook,
  initSheetwrite,
  type PivotDefinition,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";

import { sheetwriteWorkbookBackend as backend, xlsxAddon } from "../src/index.js";
import {
  book,
  columns,
  fixture,
  partNames,
  partText,
  range,
  sheet,
  sheetAt,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const CHART: ChartDefinition = {
  id: "by-region-chart",
  kind: "column",
  title: "By region",
  anchor: { row: 0, col: 6, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  series: [],
  pivot: "by-region",
  pivotValues: [0],
};

/** The same chart with every value field. */
const { pivotValues: _, ...ALL_VALUES } = CHART;

/** What core resolves for the chart: the pivot's leaf items, without its total. */
const VIEW: ChartView = {
  chart: CHART,
  series: [
    {
      name: "Sum of Amount",
      values: [1, 2],
      categories: ["East", "West"],
      categoryLevels: [],
      numberFormats: [null, null],
      categoryFormats: [null, null],
      numberLocale: null,
      truncated: false,
      referenceError: false,
    },
  ],
};

/** Workbooks saved by Excel 16.0.20625: PivotTable P1 on sheet Pivot, its PivotChart on sheet Charts. */
const excel_file = (name: string) => fixture(`excel-pivot-chart-${name}.xlsx`);

/** The row and column items of the workbook's PivotTable. */
function item_lists(bytes: Uint8Array) {
  const table = partNames(bytes).find((part) => /pivotTables\/[^/]+\.xml$/u.test(part)) ?? "";
  return partText(bytes, table).match(/<(rowItems|colItems) .*?<\/\1>/gsu);
}

/** The numbers of each series of the workbook's chart, as the file caches them; none without a chart. */
function charted_values(bytes: Uint8Array): number[][] {
  const chart = partNames(bytes).find((part) => /charts\/[^/]*chart[^/]*\d\.xml$/u.test(part));
  if (chart === undefined) return [];

  return (partText(bytes, chart).match(/<c:ser>.*?<\/c:ser>/gsu) ?? []).map((series) => {
    const values = /<c:val>.*<\/c:val>/su.exec(series)?.[0] ?? "";
    return [...values.matchAll(/<c:v>(.*?)<\/c:v>/gu)].map(([, value]) => Number(value));
  });
}

/** The one chart of sheet Charts, and the pivot of sheet Pivot. */
function charted(snapshot: WorkbookSnapshot) {
  const named = (name: string) => snapshot.sheets.find((entry) => entry.name === name);
  return { chart: named("Charts")?.charts?.[0], pivot: named("Pivot")?.pivots?.[0] };
}

const NO_BORDER = { line: { color: "none" } };
const LINE_WITH_MARKERS = {
  kind: "line",
  line: { width: 2.25, cap: "round", join: "round" },
  marker: { symbol: "circle", size: 5, line: { width: 0.75 } },
};

it.each([
  [
    "colors-1-start",
    [
      { items: ["B"], value: 0, fill: "#ff0000", ...NO_BORDER },
      { items: ["C"], value: 0, fill: "#00b050", ...NO_BORDER },
      { items: ["D"], value: 0, ...NO_BORDER },
    ],
  ],
  [
    "colors-2-b-hidden",
    [
      { items: ["C"], value: 0, fill: "#00b050", ...NO_BORDER },
      { items: ["D"], value: 0, ...NO_BORDER },
    ],
  ],
  [
    "combo-1-start",
    [
      { items: ["B"], value: 0, ...NO_BORDER },
      { items: ["C"], value: 0, ...LINE_WITH_MARKERS, secondaryAxis: true },
      { items: ["D"], value: 0, ...NO_BORDER },
    ],
  ],
  [
    "values-1-start",
    [
      { value: 0, fill: "#ff0000", ...NO_BORDER },
      { value: 1, ...LINE_WITH_MARKERS },
    ],
  ],
])(
  "reads Excel's PivotChart %s over its pivot, each format with its item",
  async (name, formats) => {
    const { chart, pivot } = charted(await fromXlsxWorkbook(await excel_file(name)));

    expect(pivot?.name).toBe("P1");
    expect(chart).toMatchObject({ kind: "column", pivot: pivot?.id, series: [] });
    expect(chart?.pivotSeries).toEqual(formats as ChartPivotSeries[]);
  },
);

it.each(["colors-1-start", "combo-1-start", "values-1-start"])(
  "writes Excel's PivotChart %s as a PivotChart again",
  async (name) => {
    const imported = await fromXlsxWorkbook(await excel_file(name));
    const bytes = await toXlsxWorkbook(imported);

    const part = partNames(bytes).find((entry) => entry.startsWith("xl/charts/sheetwrite-chart"));
    const xml = partText(bytes, part ?? "");
    expect(xml).toContain("<c:pivotSource><c:name>[]Pivot!P1</c:name>");
    // Its points are the cells of the PivotTable, on the other sheet.
    expect(xml).toContain("<c:val><c:numRef><c:f>&apos;Pivot&apos;!$B$");
    expect(charted(await fromXlsxWorkbook(bytes)).chart).toEqual(charted(imported).chart);
  },
);

it.each(["colors-1-start", "combo-1-start", "values-1-start"])(
  "lists the rows and columns of the PivotTable in %s as Excel saved them",
  async (name) => {
    const original = await excel_file(name);
    // Excel's refresh drops the chart's series formats without these lists.
    const exported = await toXlsxWorkbook(await fromXlsxWorkbook(original));
    expect(item_lists(exported)).toHaveLength(2);
    expect(item_lists(exported)).toEqual(item_lists(original));
  },
);

// Pivots of Sum and Count of Sales in which one item above Σ Values is collapsed.
it.each([
  "tabular",
  "blank-lines",
  "values-between",
  "on-columns",
  "columns-values-between",
  "three-row-fields",
])("keeps the values of a collapsed item as Excel does: %s", async (name) => {
  const original = await fixture(`excel-pivot-collapsed-${name}.xlsx`);
  const imported = await fromXlsxWorkbook(original);
  const sheets = imported.sheets.map((owner) => {
    const pivot = owner.pivots?.[0];
    // Only a charted pivot lists its items; the recorded ones without a chart get one.
    if (pivot === undefined || owner.charts?.length) return owner;
    const anchor = { ...CHART.anchor, row: 0, col: 0 };
    return { ...owner, charts: [{ ...ALL_VALUES, anchor, pivot: pivot.id }] };
  });
  const exported = await toXlsxWorkbook({ ...imported, sheets });

  expect(item_lists(exported)).toHaveLength(2);
  expect(item_lists(exported)).toEqual(item_lists(original));
  if (charted_values(original).length > 0) {
    expect(charted_values(exported)).toEqual(charted_values(original));
  }
});

it("ties each series format to its item in the PivotTable, which Excel's refresh reads", async () => {
  const bytes = await toXlsxWorkbook(await fromXlsxWorkbook(await excel_file("colors-1-start")));
  const part = (pattern: RegExp) =>
    partText(bytes, partNames(bytes).find((name) => pattern.test(name)) ?? "");
  const table = part(/pivotTables\/[^/]+\.xml$/u);
  const chart = part(/charts\/sheetwrite-chart[^/]+\.xml$/u);

  // As in Excel's own file: format i of chart 0 is item i of field 1, Kind, for the first value.
  for (const item of [0, 1, 2]) {
    expect(table).toContain(
      `<chartFormat chart="0" format="${item}" series="1"><pivotArea type="data" outline="0" fieldPosition="0"><references count="2"><reference field="4294967294" count="1" selected="0"><x v="0"/></reference><reference field="1" count="1" selected="0"><x v="${item}"/></reference></references></pivotArea></chartFormat>`,
    );
  }
  expect(table.indexOf("</chartFormats>")).toBeLessThan(table.indexOf("<pivotTableStyleInfo"));
  expect(chart).toContain('<c:fmtId val="0"/>');
  expect(chart).toMatch(/<c:pivotFmt><c:idx val="0"\/><c:spPr>.{0,40}FF0000/u);
  expect(chart).toMatch(/<c:pivotFmt><c:idx val="1"\/><c:spPr>.{0,40}00B050/u);
  // D has no fill of its own, so Excel colors it by its place.
  expect(chart).toMatch(/<c:pivotFmt><c:idx val="2"\/><c:spPr><a:ln>/u);
});

it("writes a worksheet chart over a pivot with the values it plots and reads it back over the pivot", async () => {
  // Orders at A1:B3 of Data, a pivot over them at D1 and a chart over the pivot.
  const snapshot = book([
    sheet(
      "data",
      "Data",
      [
        ["Region", "Amount"],
        ["East", 1],
        ["West", 2],
      ],
      {
        rowCount: 20,
        columns: columns(12),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: range("data", 0, 0, 2, 1),
            columns: [
              { id: "region", name: "Region" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
        pivots: [
          {
            id: "by-region",
            name: "By region",
            source: { table: "orders" },
            anchor: { row: 0, col: 3 },
            rows: [0],
            columns: [],
            values: [{ field: 1, aggregation: "SUM" }],
          },
        ],
        charts: [CHART],
      },
    ),
  ]);
  const bytes = await backend.toXlsxWorkbook(snapshot, undefined, {
    pivotCharts: new Map([["data", new Map([[CHART.id, VIEW]])]]),
  });

  const chart = partText(
    bytes,
    partNames(bytes).find((name) => name.startsWith("xl/charts/sheetwrite-chart")) ?? "",
  );
  expect(chart).toContain(
    '<c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>East</c:v></c:pt><c:pt idx="1"><c:v>West</c:v></c:pt></c:strLit></c:cat>',
  );
  expect(chart).toContain(
    '<c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit>',
  );
  expect(sheetAt(await backend.fromXlsxWorkbook(bytes)).charts).toEqual([CHART]);
});

// Sales and units of two kinds in four cities of two regions.
const CITY_ROWS = [
  ["Region", "City", "Kind", "Sales", "Units"],
  ["East", "Aa", "B", 10, 1],
  ["East", "Aa", "C", 20, 2],
  ["East", "Bb", "B", 30, 3],
  ["East", "Bb", "C", 40, 4],
  ["West", "Cc", "B", 50, 5],
  ["West", "Cc", "C", 60, 6],
];
const SALES: PivotDefinition["values"][number] = { field: 3, aggregation: "SUM" };
const UNITS: PivotDefinition["values"][number] = { field: 4, aggregation: "SUM" };

const LAYOUTS: {
  layout: string;
  pivot: Partial<PivotDefinition>;
  chart?: Partial<ChartDefinition>;
  series: [name: string, fill: string | undefined, points: number[]][];
}[] = [
  {
    layout: "values before the column field",
    pivot: { rows: [0], values: [SALES, UNITS], valuesPosition: 0 },
    series: [
      ["Sum of Sales / B", "FF0000", [40, 50]],
      ["Sum of Sales / C", "00B050", [60, 60]],
      ["Sum of Units / B", undefined, [4, 5]],
      ["Sum of Units / C", undefined, [6, 6]],
    ],
  },
  {
    layout: "values before the column field, of which the chart shows one",
    pivot: { rows: [0], values: [SALES, UNITS], valuesPosition: 0 },
    chart: { pivotValues: [1] },
    series: [
      ["Sum of Units / B", undefined, [4, 5]],
      ["Sum of Units / C", undefined, [6, 6]],
    ],
  },
  {
    layout: "values on rows",
    pivot: { rows: [0], values: [SALES, UNITS], valuesOnRows: true },
    series: [
      ["B", "FF0000", [40, 4, 50, 5]],
      ["C", "00B050", [60, 6, 60, 6]],
    ],
  },
  {
    layout: "a field's own subtotals and blank lines",
    pivot: {
      layout: "outline",
      subtotals: false,
      fields: [{ field: 0, subtotals: "automatic", subtotalsAtTop: false, blankRowAfter: true }],
    },
    series: [
      ["B", "FF0000", [10, 30, 50]],
      ["C", "00B050", [20, 40, 60]],
    ],
  },
  {
    layout: "a collapsed item",
    pivot: { collapsed: [{ field: 0, items: ["East"] }] },
    series: [
      ["B", "FF0000", [40, 50]],
      ["C", "00B050", [60, 60]],
    ],
  },
];

it.each(LAYOUTS)(
  "writes a PivotChart with its own points and formats for $layout",
  async ({ pivot, chart, series }) => {
    const bytes = await toXlsxWorkbook(
      book([
        sheet("data", "Data", CITY_ROWS, {
          rowCount: 60,
          columns: columns(30),
          pivots: [
            {
              id: "cities",
              name: "Cities",
              source: { range: range("data", 0, 0, CITY_ROWS.length - 1, 4) },
              anchor: { row: 0, col: 7 },
              rows: [0, 1],
              columns: [2],
              values: [SALES],
              ...pivot,
            },
          ],
          charts: [
            {
              ...ALL_VALUES,
              pivot: "cities",
              pivotSeries: [
                { items: ["B"], value: 0, fill: "#ff0000" },
                { items: ["C"], value: 0, fill: "#00b050" },
              ],
              ...chart,
            },
          ],
        }),
      ]),
    );
    const part = partNames(bytes).find((name) => name.startsWith("xl/charts/sheetwrite-chart"));
    const xml = partText(bytes, part ?? "");

    expect(xml).toContain("<c:name>[]Data!Cities</c:name>");
    const written = (xml.match(/<c:ser>.*?<\/c:ser>/gu) ?? []).map((text) => [
      /<c:tx>.*?<c:v>(.*?)<\/c:v>/u.exec(text)?.[1],
      /srgbClr val="(\w+)"/u.exec(text)?.[1],
      [...(/<c:val>.*<\/c:val>/u.exec(text)?.[0] ?? "").matchAll(/<c:v>(.*?)<\/c:v>/gu)].map(
        ([, value]) => Number(value),
      ),
    ]);
    expect(written).toEqual(series);
  },
);
