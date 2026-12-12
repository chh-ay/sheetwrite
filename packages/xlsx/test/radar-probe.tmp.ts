// Exports the radar survey's charts as Sheetwrite writes them, in the survey's order.
// Usage: bun --preload ../../../test-setup.ts radar-probe.tmp.ts out.xlsx
import {
  type ChartDefinition,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { book, columns, range, sheet } from "./workbook-fixtures.js";

const ROWS = 22;
const [output = "radar.xlsx"] = process.argv.slice(2);
await initSheetwrite({ addons: [xlsxAddon()] });
type Series = ChartDefinition["series"][number];
const s = (...formats: Partial<Series>[]) =>
  [1, 2].map((col, index): Series => ({
    nameRange: range("data", 0, col),
    values: range("data", 1, col, 6, col),
    categories: range("data", 1, 0, 6, 0),
    ...formats[index],
  }));
const MARKERS = s({ marker: {} }, { marker: {} });
type Spec = [string, Partial<ChartDefinition>];
const specs: Spec[] = [
  ["radar", {}],
  ["radar-markers", { series: MARKERS }],
  ["radar-filled", { radarFilled: true }],
  ["radar-labels", { series: s({ marker: {}, dataLabels: { value: true } }, { marker: {} }) }],
  ["radar-legend-right", { legend: "right" }],
  ["radar-axis-min", { axes: { y: { min: 2, max: 10 } } }],
  ["radar-no-value-labels", { axes: { y: { labelPosition: "none" } } }],
  ["radar-number-format", { series: MARKERS, axes: { y: { numberFormat: "0.0" } } }],
  ["radar-axis-deleted", { axes: { y: { hidden: true } } }],
  ["radar-gridlines-off", { axes: { y: { majorGridlines: false } } }],
  ["category-reverse", { axes: { x: { reverse: true } } }],
  ["value-minor", { axes: { y: { minorGridlines: true } } }],
  ["category-deleted", { axes: { x: { hidden: true } } }],
  ["value-major-unit", { axes: { y: { majorUnit: 3 } } }],
];
const snapshot = book([
  sheet(
    "data",
    "Data",
    [
      [null, "North", "South"],
      ["Speed", 4, 3],
      ["Power", 6, 5],
      ["Range", 5, 7],
      ["Cost", 8, 6],
      ["Comfort", 3, 4],
      ["Safety", 7, 5],
    ],
    {
      rowCount: 400,
      columns: columns(14, "number"),
      charts: specs.map(([id, extra], index): ChartDefinition => ({
        id,
        kind: "radar",
        title: "Chart Title",
        legend: "top",
        anchor: { row: index * ROWS, col: 4, offsetX: 0, offsetY: 0, width: 640, height: 384 },
        series: s(),
        ...extra,
      })),
    },
  ),
]);
await Bun.write(output, await toXlsxWorkbook(SheetwriteStore.fromSnapshot(snapshot)));
