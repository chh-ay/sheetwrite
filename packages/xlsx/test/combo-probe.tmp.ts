// Exports the combo survey's charts as Sheetwrite writes them, in the survey's order.
// Usage: bun --preload ../../test-setup.ts combo-probe.tmp.ts out.xlsx
import {
  type ChartDefinition,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { book, columns, range, sheet } from "./workbook-fixtures.js";

const ROWS = 15;
const [output = "combo.xlsx"] = process.argv.slice(2);
await initSheetwrite({ addons: [xlsxAddon()] });
type Series = ChartDefinition["series"][number];
const base = [1, 2, 3].map((col): Series => ({
  nameRange: range("data", 0, col),
  values: range("data", 1, col, 4, col),
  categories: range("data", 1, 0, 4, 0),
}));
const s = (...formats: Partial<Series>[]) =>
  base.map((entry, index) => ({ ...entry, ...formats[index] }));
const PRESET = { gapWidth: 150, overlap: 0 };
type Spec = [string, ChartDefinition["kind"], Partial<ChartDefinition>];
const specs: Spec[] = [
  ["area-column-line", "area", { series: s({}, { kind: "column" }, { kind: "line", marker: {} }) }],
  ["column-column-secondary", "column", { series: s({}, {}, { secondaryAxis: true }) }],
  ["column-line-secondary", "column", { series: s({}, {}, { kind: "line", secondaryAxis: true }) }],
  ["column-line", "column", { series: s({}, {}, { kind: "line" }) }],
  [
    "custom-mixed",
    "column",
    { series: s({}, { kind: "area" }, { kind: "line", marker: {}, secondaryAxis: true }) },
  ],
  [
    "legend-right",
    "column",
    { legend: "right", series: s({}, {}, { kind: "line", secondaryAxis: true }) },
  ],
  ["line-area-secondary", "line", { series: s({}, {}, { kind: "area", secondaryAxis: true }) }],
  [
    "percentcolumn-line-secondary",
    "column",
    { grouping: "percentStacked", series: s({}, {}, { kind: "line", secondaryAxis: true }) },
  ],
  [
    "secondary-category-shown",
    "column",
    { axes: { x2: { hidden: false } }, series: s({}, {}, { kind: "line", secondaryAxis: true }) },
  ],
  [
    "secondary-format",
    "column",
    {
      axes: { y2: { max: 0.5, numberFormat: "0%" }, y2Title: "Share" },
      series: s({}, {}, { kind: "line", secondaryAxis: true }),
    },
  ],
  [
    "secondary-labels",
    "column",
    {
      series: s(
        {},
        {},
        { kind: "line", marker: {}, secondaryAxis: true, dataLabels: { value: true } },
      ),
    },
  ],
  ["stackedarea-column", "area", { grouping: "stacked", series: s({}, {}, { kind: "column" }) }],
  [
    "stackedcolumn-linemarkers-secondary",
    "column",
    { grouping: "stacked", series: s({}, {}, { kind: "line", marker: {}, secondaryAxis: true }) },
  ],
  [
    "stackedline-secondary",
    "column",
    {
      series: s(
        {},
        { kind: "line", grouping: "stacked", secondaryAxis: true },
        { kind: "line", grouping: "stacked", secondaryAxis: true },
      ),
    },
  ],
  ["preset-column-line", "column", { ...PRESET, series: s({}, {}, { kind: "line" }) }],
  [
    "preset-column-line-secondary",
    "column",
    { ...PRESET, series: s({}, {}, { kind: "line", secondaryAxis: true }) },
  ],
  [
    "preset-stackedarea-column",
    "area",
    { ...PRESET, grouping: "stacked", series: s({}, {}, { kind: "column" }) },
  ],
];
const snapshot = book([
  sheet(
    "data",
    "Data",
    [
      [null, "North", "South", "Share"],
      ["Q1", 40, 30, 0.12],
      ["Q2", 60, 50, 0.18],
      ["Q3", 50, 70, 0.15],
      ["Q4", 80, 60, 0.25],
    ],
    {
      rowCount: 600,
      columns: columns(14, "number"),
      charts: specs.map(([id, kind, extra], index): ChartDefinition => ({
        id,
        kind,
        title: "Chart Title",
        legend: "bottom",
        anchor: { row: index * ROWS, col: 5, offsetX: 0, offsetY: 0, width: 640, height: 384 },
        series: [],
        ...extra,
      })),
    },
  ),
]);
await Bun.write(output, await toXlsxWorkbook(SheetwriteStore.fromSnapshot(snapshot)));
