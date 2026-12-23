import { beforeAll, expect, it } from "bun:test";

import { type DashboardExport, initSheetwrite, type WorkbookSnapshot } from "@sheetwrite/core";

import { sheetwriteWorkbookBackend as backend } from "../src/index.js";
import {
  book,
  cellTexts,
  collectWarnings,
  editParts,
  partNames,
  partText,
  range,
  sheet,
  sheetNamed,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

const CHART = {
  id: "chart",
  kind: "column" as const,
  title: "By region",
  anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  series: [],
  pivot: "by-region",
};

/** Orders on Data, and the dashboard Dash with a pivot, a slicer, a chart and a KPI card. */
function snapshot(): WorkbookSnapshot {
  return book(
    [
      sheet(
        "data",
        "Data",
        [
          ["Region", "Amount"],
          ["East", 1],
          ["West", 2],
        ],
        {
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
        },
      ),
      sheet("dash", "Dash", [], {
        kind: "dashboard",
        rowCount: 0,
        columns: [],
        dashboard: {
          items: [
            { id: "sales", box: { x: 0, y: 0, w: 4, h: 4 }, kind: "pivot", pivot: "by-region" },
            {
              id: "region",
              box: { x: 4, y: 0, w: 2, h: 4 },
              kind: "slicer",
              field: { table: "orders", column: "region" },
              selected: ["West"],
            },
            { id: "kpi", box: { x: 6, y: 0, w: 2, h: 2 }, kind: "kpi", measure: "total" },
            { id: "chart-item", box: { x: 0, y: 4, w: 6, h: 8 }, kind: "chart", chart: "chart" },
          ],
        },
        pivots: [
          {
            id: "by-region",
            name: "By region",
            source: { table: "orders" },
            anchor: { row: 0, col: 0 },
            rows: [0],
            columns: [],
            values: [{ field: 1, aggregation: "SUM", numberFormat: "0.00" }],
          },
        ],
        charts: [CHART],
      }),
    ],
    {
      dataModel: {
        relationships: [],
        measures: [
          { id: "total", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" },
        ],
      },
    },
  );
}

/** What core computes for Dash with the West slicer: the static values of each item. */
const DASHBOARDS: DashboardExport[] = [
  {
    sheet: "dash",
    items: [
      {
        id: "sales",
        cells: [["By region"], ["Region", "Sum of Amount"], ["West", 2], ["Total", 2]],
        numberFormats: [[null], [null, null], [null, "0.00"], [null, "0.00"]],
      },
      { id: "region", cells: [["Region"], ["West"]], numberFormats: [[null], [null]] },
      { id: "kpi", cells: [["Total"], [2]], numberFormats: [[null], [null]] },
      {
        id: "chart-item",
        cells: [],
        numberFormats: [],
        chart: {
          chart: CHART,
          series: [
            {
              name: "Sum of Amount",
              values: [2],
              categories: ["West"],
              categoryLevels: [],
              numberFormats: ["0.00"],
              categoryFormats: [null],
              numberLocale: null,
              truncated: false,
              referenceError: false,
            },
          ],
        },
      },
    ],
  },
];

it("writes a dashboard as a worksheet of its values and a chart, and opens it as the same dashboard", async () => {
  const { warnings, onWarning: on_warning } = collectWarnings();
  const bytes = await backend.toXlsxWorkbook(
    snapshot(),
    { onWarning: on_warning },
    { dashboards: DASHBOARDS },
  );

  const xml = partText(bytes, "xl/worksheets/sheet2.xml");
  const texts = cellTexts(bytes, "xl/worksheets/sheet2.xml");
  // Each item starts at its box: the pivot at A1, the slicer at E1, the KPI card at G1.
  for (const [ref, value] of [
    ["A1", "By region"],
    ["A3", "West"],
    ["E1", "Region"],
    ["E2", "West"],
    ["G1", "Total"],
  ] as const) {
    expect(texts.get(ref)).toBe(value);
  }
  expect(xml).toMatch(/<c r="B3"[^>]*><v>2<\/v><\/c>/u);
  expect(xml).toMatch(/<c r="G2"[^>]*><v>2<\/v><\/c>/u);
  // No native pivot: the dashboard's pivot stays in metadata, so the chart is not a PivotChart.
  expect(partNames(bytes).filter((name) => name.startsWith("xl/pivotTables/"))).toEqual([]);
  const chart_part =
    partNames(bytes).find((name) => name.startsWith("xl/charts/sheetwrite-chart")) ?? "";
  const chart = partText(bytes, chart_part);
  // The chart reads West and 2 where the pivot item wrote them, with the values as its cache.
  expect(chart).toContain(
    '<c:cat><c:strRef><c:f>&apos;Dash&apos;!$A$3:$A$3</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>West</c:v></c:pt></c:strCache></c:strRef></c:cat>',
  );
  expect(chart).toContain(
    '<c:val><c:numRef><c:f>&apos;Dash&apos;!$B$3:$B$3</c:f><c:numCache><c:formatCode>0.00</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val>',
  );
  expect(chart).not.toContain("<c:pivotSource>");
  expect(warnings.map((warning) => warning.message)).toEqual([
    "Dashboard sheets were written as worksheets of their current values and charts; they are interactive only in Sheetwrite",
  ]);

  const reopen_warnings = collectWarnings();
  const reopened = await backend.fromXlsxWorkbook(bytes, { onWarning: reopen_warnings.onWarning });
  const authored = sheetNamed(snapshot(), "Dash");
  expect(sheetNamed(reopened, "Dash")).toMatchObject({
    kind: "dashboard",
    rowCount: 0,
    columns: [],
    cells: [],
    dashboard: authored.dashboard,
    pivots: authored.pivots,
    charts: authored.charts,
  });
  expect(reopen_warnings.warnings).toEqual([]);
});

it("opens a dashboard whose pivot lost its table, and names the pivot", async () => {
  const saved = await backend.toXlsxWorkbook(snapshot(), undefined, { dashboards: DASHBOARDS });
  // Table Design > Convert to Range in Excel leaves the cells and takes the table's part away.
  const without_table = editParts(saved, {
    "[Content_Types].xml": (xml) => xml.replace(/<Override PartName="\/xl\/tables\/[^>]*>/gu, ""),
    "xl/tables/table1.xml": null,
    "xl/worksheets/_rels/sheet1.xml.rels": null,
    "xl/worksheets/sheet1.xml": (xml) => xml.replace(/<tableParts.*<\/tableParts>/u, ""),
  });
  const { warnings, onWarning: on_warning } = collectWarnings();

  const opened = await backend.fromXlsxWorkbook(without_table, { onWarning: on_warning });

  expect(sheetNamed(opened, "Dash").pivots?.map(({ source }) => source)).toEqual([
    { table: "orders", invalid: true },
  ]);
  expect(warnings).toContainEqual({
    code: "unsupported-feature",
    message:
      "The dashboard's pivot table By region shows #REF! because its source is not in the file",
    sheet: "Dash",
  });
});

it("writes an empty worksheet for a dashboard exported without computed values", async () => {
  const bytes = await backend.toXlsxWorkbook(snapshot());
  expect(partText(bytes, "xl/worksheets/sheet2.xml")).not.toContain("<c ");
});

// OOXML has no literal categories with levels, and Excel draws nothing for a reference to
// `#REF!`, so the chart's points are written under the chart and its categories read them.
it("writes the points of a chart with category levels under it when no pivot item holds them", async () => {
  const series = {
    name: "Sum of Amount",
    values: [2, 1, 3],
    categories: ["Online", "Retail", "Retail"],
    categoryLevels: [{ labels: ["East", null, "West"], formats: [null, null, null] }],
    numberFormats: ["0.00", "0.00", "0.00"],
    categoryFormats: [null, null, null],
    numberLocale: null,
    truncated: false,
    referenceError: false,
  };
  const chart_only: DashboardExport[] = [
    {
      sheet: "dash",
      items: [
        {
          id: "chart-item",
          cells: [],
          numberFormats: [],
          chart: { chart: CHART, series: [series] },
        },
      ],
    },
  ];
  const bytes = await backend.toXlsxWorkbook(snapshot(), undefined, { dashboards: chart_only });
  const texts = cellTexts(bytes, "xl/worksheets/sheet2.xml");
  // The chart item's box starts at A5: the series name heads its values, the regions sit left of
  // the segments.
  expect(["C5", "A6", "B6", "B7", "A8", "B8"].map((ref) => texts.get(ref))).toEqual([
    "Sum of Amount",
    "East",
    "Online",
    "Retail",
    "West",
    "Retail",
  ]);
  const chart = partText(
    bytes,
    partNames(bytes).find((name) => name.startsWith("xl/charts/sheetwrite-chart")) ?? "",
  );
  expect(chart).toContain("<c:cat><c:multiLvlStrRef><c:f>&apos;Dash&apos;!$A$6:$B$8</c:f>");
  expect(chart).toContain("<c:val><c:numRef><c:f>&apos;Dash&apos;!$C$6:$C$8</c:f>");
  expect(chart).not.toContain("#REF!");
});
