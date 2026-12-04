// Excel's Chart Design tab and Chart Elements button as edits of a chart
// definition: Add Chart Element, Quick Layout, Change Colors and Chart
// Styles. Each preset is a row of data, so a correction from the
// chart-quick-layouts-and-styles Excel check is a one-row change.

import type {
  ChartColors,
  ChartDataLabels,
  ChartDefinition,
  ChartKind,
  ChartLabelPosition,
} from "./types/chart.js";

/** The elements of Excel's Chart Elements button and Add Chart Element menu. */
export type ChartElement = "axisTitles" | "chartTitle" | "dataLabels" | "gridlines" | "legend";

/** Excel's placeholder texts for a new chart title and axis title. */
export const CHART_TITLE_TEXT = "Chart Title";
export const AXIS_TITLE_TEXT = "Axis Title";

type Legend = NonNullable<ChartDefinition["legend"]>;

/**
 * One Quick Layout: whether it has a chart title, its legend, its axis titles
 * (`both`, `vertical` or none), its data labels (a position, `auto` for the
 * kind's default, or none) and whether the value axis has major gridlines.
 */
type QuickLayout = readonly [
  title: boolean,
  legend: Legend,
  axisTitles: "both" | "vertical" | "none",
  labels: ChartLabelPosition | "auto" | "none",
  gridlines: boolean,
];

/**
 * [INFERENCE] Excel 365's Layout 1 to 11 for column, bar, line, area and
 * scatter charts, to be confirmed by the chart-quick-layouts-and-styles check.
 */
const CARTESIAN_LAYOUTS: readonly QuickLayout[] = [
  [true, "right", "none", "none", true],
  [true, "top", "none", "outsideEnd", false],
  [true, "bottom", "none", "none", true],
  [false, "bottom", "none", "outsideEnd", true],
  [true, "none", "vertical", "none", true],
  [true, "none", "vertical", "none", true],
  [false, "right", "both", "none", true],
  [true, "none", "both", "none", false],
  [true, "right", "both", "none", true],
  [true, "right", "none", "auto", true],
  [false, "right", "none", "none", false],
];

/** [INFERENCE] Excel 365's Layout 1 to 7 for pie and doughnut charts. */
const ROUND_LAYOUTS: readonly QuickLayout[] = [
  [true, "none", "none", "bestFit", false],
  [true, "top", "none", "bestFit", false],
  [false, "bottom", "none", "none", false],
  [false, "none", "none", "center", false],
  [true, "none", "none", "bestFit", false],
  [true, "right", "none", "bestFit", false],
  [false, "right", "none", "none", false],
];

/** Whether `kind` draws slices, not axes. */
function is_round(kind: ChartKind): boolean {
  return kind === "pie" || kind === "doughnut";
}

/** The Quick Layouts of a chart of `kind`, as Layout 1 onward. */
export function quickLayoutCount(kind: ChartKind): number {
  return (is_round(kind) ? ROUND_LAYOUTS : CARTESIAN_LAYOUTS).length;
}

/** Data labels as a pie's layouts show them: the category and the percentage. */
function layout_labels(kind: ChartKind, position: QuickLayout[3]): ChartDataLabels | undefined {
  if (position === "none") return undefined;
  const parts: ChartDataLabels = is_round(kind)
    ? { category: true, percent: true }
    : { value: true };
  return position === "auto" ? parts : { ...parts, position };
}

/** `chart` with every key of `fields` set, and each `undefined` one removed. */
function with_fields(chart: ChartDefinition, fields: Partial<ChartDefinition>): ChartDefinition {
  const next: Record<string, unknown> = { ...chart, ...fields };
  for (const key of Object.keys(fields)) if (next[key] === undefined) delete next[key];
  return next as unknown as ChartDefinition;
}

/** `axes` without its empty keys, or undefined when none is left. */
function compact_axes(axes: ChartDefinition["axes"]): ChartDefinition["axes"] {
  const entries = Object.entries(axes ?? {}).filter(
    ([, value]) =>
      value !== undefined && !(typeof value === "object" && Object.keys(value).length === 0),
  );
  return entries.length === 0 ? undefined : Object.fromEntries(entries);
}

/** The axis that plots values: `y`, or `x` in a bar chart. */
function value_axis(kind: ChartKind): "x" | "y" {
  return kind === "bar" ? "x" : "y";
}

/** `chart` with the value axis's major gridlines on or off; on is Excel's default. */
function with_value_gridlines(chart: ChartDefinition, on: boolean): ChartDefinition {
  const key = value_axis(chart.kind);
  const { majorGridlines: _gridlines, ...axis } = chart.axes?.[key] ?? {};
  return with_fields(chart, {
    axes: compact_axes({ ...chart.axes, [key]: on ? axis : { ...axis, majorGridlines: false } }),
  });
}

/** Chart Design › Quick Layout › Layout `number` (from 1). */
export function applyQuickLayout(chart: ChartDefinition, number: number): ChartDefinition {
  const layout = (is_round(chart.kind) ? ROUND_LAYOUTS : CARTESIAN_LAYOUTS)[number - 1];
  if (layout === undefined) return chart;
  const [title, legend, axis_titles, labels, gridlines] = layout;
  const axes = {
    ...chart.axes,
    xTitle: axis_titles === "both" ? (chart.axes?.xTitle ?? AXIS_TITLE_TEXT) : undefined,
    yTitle: axis_titles === "none" ? undefined : (chart.axes?.yTitle ?? AXIS_TITLE_TEXT),
  };
  const laid_out = with_fields(chart, {
    title: title ? (chart.title ?? CHART_TITLE_TEXT) : undefined,
    legend,
    axes: compact_axes(axes),
    dataLabels: layout_labels(chart.kind, labels),
  });
  return is_round(chart.kind) ? laid_out : with_value_gridlines(laid_out, gridlines);
}

/** Whether `chart` shows `element`, as the Chart Elements check boxes show it. */
export function hasChartElement(chart: ChartDefinition, element: ChartElement): boolean {
  switch (element) {
    case "axisTitles":
      return chart.axes?.xTitle !== undefined || chart.axes?.yTitle !== undefined;
    case "chartTitle":
      return chart.title !== undefined;
    case "dataLabels":
      return chart.dataLabels !== undefined;
    case "gridlines":
      return chart.axes?.[value_axis(chart.kind)]?.majorGridlines !== false;
    case "legend":
      return chart.legend !== "none";
  }
}

/** Chart Elements: show or hide `element`, as its check box does. */
export function setChartElement(
  chart: ChartDefinition,
  element: ChartElement,
  on: boolean,
): ChartDefinition {
  switch (element) {
    case "axisTitles":
      return with_fields(chart, {
        axes: compact_axes({
          ...chart.axes,
          xTitle: on ? (chart.axes?.xTitle ?? AXIS_TITLE_TEXT) : undefined,
          yTitle: on ? (chart.axes?.yTitle ?? AXIS_TITLE_TEXT) : undefined,
        }),
      });
    case "chartTitle":
      return with_fields(chart, { title: on ? (chart.title ?? CHART_TITLE_TEXT) : undefined });
    case "dataLabels":
      return with_fields(chart, {
        dataLabels: on ? (chart.dataLabels ?? layout_labels(chart.kind, "auto")) : undefined,
      });
    case "gridlines":
      return with_value_gridlines(chart, on);
    case "legend":
      // Excel shows a legend on the right when the box is checked.
      return with_fields(chart, { legend: on ? "right" : "none" });
  }
}

/** Change Colors: `undefined` is Colorful Palette 1. */
export function applyChartColors(
  chart: ChartDefinition,
  colors: ChartColors | undefined,
): ChartDefinition {
  return with_fields(chart, { colors });
}

/**
 * One Chart Style: its data labels, whether the value axis has major
 * gridlines, and a dark chart area, as Excel's darker styles have.
 */
type ChartStyle = readonly [
  labels: ChartLabelPosition | "auto" | "none",
  gridlines: boolean,
  dark: boolean,
];

/**
 * [INFERENCE] The look of Style 1 onward, which every kind shares up to its
 * count, to be confirmed by the chart-quick-layouts-and-styles check.
 */
const CHART_STYLES: readonly ChartStyle[] = [
  ["none", true, false],
  ["auto", false, false],
  ["none", true, false],
  ["none", false, false],
  ["none", true, false],
  ["none", true, false],
  ["auto", true, false],
  ["none", true, true],
  ["auto", false, false],
  ["none", true, false],
  ["none", false, false],
  ["auto", true, true],
  ["none", true, false],
  ["none", true, true],
  ["none", true, false],
];

/**
 * [INFERENCE] Each kind's Office chart style ID of Style 1 and its number of
 * styles; Style N has the ID of Style 1 plus N − 1.
 */
const STYLE_IDS: Readonly<Record<ChartKind, readonly [first: number, count: number]>> = {
  column: [201, 14],
  bar: [216, 13],
  line: [227, 15],
  area: [276, 11],
  pie: [251, 12],
  doughnut: [251, 10],
  scatter: [240, 13],
};

/** The number of Chart Styles of a chart of `kind`. */
export function chartStyleCount(kind: ChartKind): number {
  return STYLE_IDS[kind][1];
}

/** The Chart Styles number (from 1) of `chart`'s style ID, or null when it is none of them. */
export function chartStyleNumber(chart: ChartDefinition): number | null {
  if (chart.style === undefined) return null;
  const [first, count] = STYLE_IDS[chart.kind];
  const number = chart.style - first + 1;
  return number >= 1 && number <= count ? number : null;
}

/** The chart area of the dark styles: Excel's Text 1, under light text. */
const DARK_CHART_AREA = { fill: "#404040", line: { color: "none" } } as const;

/** Chart Design › Chart Styles › Style `number` (from 1). */
export function applyChartStyle(chart: ChartDefinition, number: number): ChartDefinition {
  const [first, count] = STYLE_IDS[chart.kind];
  const style = CHART_STYLES[number - 1];
  if (style === undefined || number > count) return chart;
  const [labels, gridlines, dark] = style;
  const styled = with_fields(chart, {
    style: first + number - 1,
    dataLabels: layout_labels(chart.kind, labels),
    chartArea: dark ? DARK_CHART_AREA : undefined,
  });
  return is_round(chart.kind) ? styled : with_value_gridlines(styled, gridlines);
}
