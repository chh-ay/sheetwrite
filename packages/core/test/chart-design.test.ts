import { describe, expect, it } from "bun:test";

import {
  applyChartColors,
  applyChartStyle,
  applyQuickLayout,
  chartStyleNumber,
  hasChartElement,
  setChartElement,
} from "../src/chart-design.js";
import type { ChartDefinition, ChartKind } from "../src/types/chart.js";

function chart(kind: ChartKind, fields: Partial<ChartDefinition> = {}): ChartDefinition {
  return {
    id: "c",
    kind,
    anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 400, height: 300 },
    series: [{ values: { sheet: "s", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } } }],
    ...fields,
  };
}

describe("Chart Design", () => {
  it.each<[string, ChartDefinition, Partial<ChartDefinition>]>([
    [
      "Layout 2 of a column chart",
      applyQuickLayout(chart("column", { axes: { xTitle: "Month" } }), 2),
      {
        title: "Chart Title",
        legend: "top",
        dataLabels: { value: true, position: "outsideEnd" },
        // Excel's Layout 2 deletes the value axis (`c:delete val="1"`).
        axes: { y: { majorGridlines: false, hidden: true } },
      },
    ],
    // The layouts and styles below are Excel 16.0.20625's.
    [
      "Layout 11 of a line chart deletes both axes",
      applyQuickLayout(chart("line"), 11),
      {
        legend: "none",
        axes: { x: { hidden: true }, y: { majorGridlines: false, hidden: true } },
      },
    ],
    [
      "Layout 12 of a line chart, which Excel has and the others lack",
      applyQuickLayout(chart("line", { title: "Sales" }), 12),
      { legend: "right" },
    ],
    [
      "Layout 10 of a line chart keeps its own axis title",
      applyQuickLayout(chart("line", { title: "Sales", axes: { xTitle: "Month" } }), 10),
      { title: "Sales", legend: "right", axes: { xTitle: "Month", yTitle: "Axis Title" } },
    ],
    [
      "Layout 4 of a column chart has value labels and no gridlines",
      applyQuickLayout(chart("column"), 4),
      {
        legend: "bottom",
        dataLabels: { value: true, position: "outsideEnd" },
        axes: { y: { majorGridlines: false } },
      },
    ],
    ["a bar chart has no Layout 11", applyQuickLayout(chart("bar"), 11), {}],
    [
      "Layout 1 of a pie chart",
      applyQuickLayout(chart("pie", { legend: "bottom" }), 1),
      {
        title: "Chart Title",
        legend: "none",
        dataLabels: { category: true, percent: true, position: "bestFit" },
      },
    ],
    [
      "Layout 2 of a pie chart shows the percentage only",
      applyQuickLayout(chart("pie"), 2),
      { title: "Chart Title", legend: "top", dataLabels: { percent: true, position: "bestFit" } },
    ],
    [
      "Layout 5 of a column chart adds a data table with legend keys",
      applyQuickLayout(chart("column"), 5),
      {
        title: "Chart Title",
        legend: "none",
        axes: { yTitle: "Axis Title" },
        dataTable: { legendKeys: true },
      },
    ],
    [
      "Layout 3 of a line chart takes its data table away",
      applyQuickLayout(chart("line", { dataTable: { legendKeys: true } }), 3),
      { title: "Chart Title", legend: "bottom" },
    ],
    [
      "Style 2 of a column chart",
      applyChartStyle(chart("column"), 2),
      {
        style: 202,
        legend: "top",
        dataLabels: { value: true, position: "outsideEnd" },
        axes: { y: { majorGridlines: false }, x: { majorGridlines: true } },
      },
    ],
    [
      "Style 9 of a column chart fills the chart area",
      applyChartStyle(chart("column"), 9),
      { style: 209, legend: "bottom", chartArea: { fill: "#595959", line: { color: "none" } } },
    ],
    [
      "Layout 2 of a radar chart has value labels and the legend at the top",
      applyQuickLayout(chart("radar"), 2),
      { title: "Chart Title", legend: "top", dataLabels: { value: true, position: "outsideEnd" } },
    ],
    ["Style 1 of a radar chart", applyChartStyle(chart("radar"), 1), { style: 317, legend: "top" }],
    [
      "Change Colors back to Colorful Palette 1",
      applyChartColors(chart("bar", { colors: "colorful3" }), undefined),
      {},
    ],
  ])("%s", (_label, result, fields) => {
    const kind = result.kind;
    expect(result).toEqual(chart(kind, fields));
  });

  it("turns each Chart Elements box on and off", () => {
    const plain = chart("bar");
    for (const element of [
      "axisTitles",
      "chartTitle",
      "dataLabels",
      "dataTable",
      "gridlines",
      "legend",
    ] as const) {
      const on = setChartElement(plain, element, true);
      const off = setChartElement(on, element, false);
      expect(hasChartElement(on, element), element).toBe(true);
      expect(hasChartElement(off, element), element).toBe(false);
    }
    // A bar chart's value axis is its horizontal axis.
    expect(setChartElement(plain, "gridlines", false).axes).toEqual({
      x: { majorGridlines: false },
    });
  });

  it("names the Chart Styles entry of a style ID, and none for another kind's", () => {
    expect(chartStyleNumber(chart("line", { style: 229 }))).toBe(3);
    expect(chartStyleNumber(chart("column", { style: 300 }))).toBe(null);
  });
});
