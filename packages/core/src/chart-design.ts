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
export type ChartElement =
  | "axisTitles"
  | "chartTitle"
  | "dataLabels"
  | "dataTable"
  | "gridlines"
  | "legend"
  | "axes";

/** Excel's placeholder texts for a new chart title and axis title. */
const CHART_TITLE_TEXT = "Chart Title";
const AXIS_TITLE_TEXT = "Axis Title";

type Legend = NonNullable<ChartDefinition["legend"]>;

/** A preset's data labels: their parts and position, or none. */
type PresetLabels =
  | "none"
  | (Omit<ChartDataLabels, "position" | "numberFormat"> & {
      readonly position: ChartLabelPosition;
    });

/**
 * One Quick Layout: whether it has a chart title, its legend, its axis titles
 * (`both`, `vertical` or none), its data labels, and whether the value and
 * the category axes have major gridlines.
 */
type QuickLayout = readonly [
  title: boolean,
  legend: Legend,
  axisTitles: "both" | "vertical" | "none",
  labels: PresetLabels,
  valueGridlines: boolean,
  categoryGridlines: boolean,
  /** The axes the layout deletes (XLSX `c:delete`); absent keeps both. */
  hiddenAxes?: "value" | "both",
];

/**
 * Excel 16.0.20625's Layout 1 onward for each kind, read back from
 * `Chart.ApplyLayout` (the chart-quick-layouts-and-styles check). Bar charts
 * have 10, area charts 8 and line charts 12; Layouts 2, 8 and 11 delete axes. Layout 5 of the kinds with a data table also
 * adds one, with legend keys (`DATA_TABLE_LAYOUT`).
 */
const QUICK_LAYOUTS: Readonly<Record<ChartKind, readonly QuickLayout[]>> = {
  column: [
    [true, "right", "none", "none", true, false],
    [true, "top", "none", { value: true, position: "outsideEnd" }, false, false, "value"],
    [true, "bottom", "none", "none", true, false],
    [false, "bottom", "none", { value: true, position: "outsideEnd" }, false, false],
    [true, "none", "vertical", "none", true, false],
    [true, "none", "vertical", "none", true, false],
    [false, "right", "both", "none", true, false],
    [true, "none", "both", "none", false, false],
    [true, "right", "both", "none", true, false],
    [true, "right", "none", { value: true, position: "insideEnd" }, true, false],
    [false, "right", "none", "none", true, false],
  ],
  bar: [
    [true, "right", "none", "none", true, false],
    [true, "top", "none", { value: true, position: "outsideEnd" }, false, false, "value"],
    [true, "bottom", "none", "none", true, false],
    [false, "bottom", "none", { value: true, position: "outsideEnd" }, false, false],
    [true, "none", "none", "none", true, false],
    [true, "none", "vertical", "none", true, false],
    [false, "right", "both", "none", true, false],
    [true, "right", "both", "none", true, false],
    [true, "right", "none", { value: true, position: "insideEnd" }, true, false],
    [false, "right", "none", "none", true, false],
  ],
  line: [
    [true, "right", "vertical", "none", true, false],
    [true, "top", "none", { value: true, position: "right" }, false, false, "value"],
    [true, "bottom", "none", "none", true, false],
    [false, "bottom", "none", "none", false, false],
    [true, "none", "vertical", "none", true, false],
    [true, "none", "vertical", "none", true, false],
    [false, "right", "both", "none", true, false],
    [true, "bottom", "none", { value: true, position: "center" }, false, false, "value"],
    [true, "right", "none", { value: true, position: "right" }, true, false],
    [true, "right", "both", "none", true, false],
    [false, "none", "none", "none", false, false, "both"],
    [false, "right", "none", "none", true, false],
  ],
  area: [
    [true, "right", "vertical", "none", true, false],
    [true, "top", "none", "none", true, false],
    [true, "bottom", "none", "none", true, false],
    [false, "bottom", "none", { value: true, position: "center" }, false, false],
    [true, "none", "none", "none", true, false],
    [true, "right", "both", "none", true, false],
    [true, "right", "none", "none", true, false],
    [false, "right", "none", "none", true, false],
  ],
  scatter: [
    [true, "right", "both", "none", true, false],
    [
      true,
      "top",
      "none",
      { value: true, category: true, position: "right" },
      false,
      false,
      "value",
    ],
    [false, "right", "both", "none", true, true],
    [false, "bottom", "none", "none", false, false],
    [true, "right", "both", { value: true, category: true, position: "right" }, true, false],
    [true, "right", "both", { category: true, position: "right" }, true, false],
    [true, "right", "none", { value: true, category: true, position: "right" }, true, true],
    [true, "bottom", "none", "none", true, true],
    [true, "right", "both", "none", true, false],
    [false, "right", "both", "none", true, true],
    [false, "right", "none", "none", true, false],
  ],
  pie: [
    [true, "none", "none", { category: true, percent: true, position: "bestFit" }, false, false],
    [true, "top", "none", { percent: true, position: "bestFit" }, false, false],
    [false, "bottom", "none", "none", false, false],
    [false, "none", "none", { value: true, category: true, position: "bestFit" }, false, false],
    [true, "none", "none", { category: true, position: "bestFit" }, false, false],
    [true, "right", "none", { percent: true, position: "bestFit" }, false, false],
    [false, "right", "none", "none", false, false],
  ],
  doughnut: [
    [true, "none", "none", { category: true, percent: true, position: "center" }, false, false],
    [true, "top", "none", { percent: true, position: "center" }, false, false],
    [false, "bottom", "none", "none", false, false],
    [false, "none", "none", { value: true, category: true, position: "center" }, false, false],
    [true, "none", "none", { category: true, position: "center" }, false, false],
    [true, "right", "none", { percent: true, position: "center" }, false, false],
    [false, "right", "none", "none", false, false],
  ],
  // Excel 16.0.20625's four radar layouts; Layouts 2 and 3 read back the same.
  radar: [
    [true, "right", "none", "none", true, false],
    [true, "top", "none", { value: true, position: "outsideEnd" }, true, false],
    [true, "top", "none", { value: true, position: "outsideEnd" }, true, false],
    [false, "right", "none", "none", true, false],
  ],
};

/** Whether `kind` draws slices, not axes. */
function is_round(kind: ChartKind): boolean {
  return kind === "pie" || kind === "doughnut";
}

/** The kinds Excel 16.0.20625 draws a data table for: `HasDataTable` stays false on the others. */
const DATA_TABLE_KINDS: ReadonlySet<ChartKind> = new Set(["column", "bar", "line", "area"]);

/**
 * Whether a chart of `kind` can have axis titles, as Chart Elements › Axis
 * Titles offers them: not a pie or doughnut, which has no axes, nor a radar,
 * whose axes Excel 16.0.20625 gives no title.
 */
export function chartHasAxisTitles(kind: ChartKind): boolean {
  return !is_round(kind) && kind !== "radar";
}

/** Whether a chart of `kind` can show a data table, as Chart Elements › Data Table offers it. */
export function chartHasDataTable(kind: ChartKind): boolean {
  return DATA_TABLE_KINDS.has(kind);
}

/** The Quick Layout that adds a data table with legend keys, and every other one removes. */
const DATA_TABLE_LAYOUT = 5;

/** The Quick Layouts of a chart of `kind`, as Layout 1 onward. */
export function quickLayoutCount(kind: ChartKind): number {
  return QUICK_LAYOUTS[kind].length;
}

/** The data labels a preset shows, or undefined for none. */
function preset_labels(labels: PresetLabels): ChartDataLabels | undefined {
  return labels === "none" ? undefined : { ...labels };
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

/** `chart` with both axes' major gridlines as a preset sets them; the category axis has none by default. */
function with_preset_gridlines(
  chart: ChartDefinition,
  value_on: boolean,
  category_on: boolean,
): ChartDefinition {
  if (is_round(chart.kind)) return chart;
  const with_value = with_value_gridlines(chart, value_on);
  const key = value_axis(chart.kind) === "x" ? "y" : "x";
  const { majorGridlines: _gridlines, ...axis } = with_value.axes?.[key] ?? {};
  return with_fields(with_value, {
    axes: compact_axes({
      ...with_value.axes,
      [key]: category_on ? { ...axis, majorGridlines: true } : axis,
    }),
  });
}

/** Chart Design › Quick Layout › Layout `number` (from 1). */
export function applyQuickLayout(chart: ChartDefinition, number: number): ChartDefinition {
  const layout = QUICK_LAYOUTS[chart.kind][number - 1];
  if (layout === undefined) return chart;
  const [title, legend, axis_titles, labels, value_gridlines, category_gridlines, hidden] = layout;
  const value_key = value_axis(chart.kind);
  const category_key = value_key === "x" ? "y" : "x";
  const hidden_axis = (key: "x" | "y", on: boolean) => {
    const { hidden: _hidden, ...axis } = chart.axes?.[key] ?? {};
    return on ? { ...axis, hidden: true } : axis;
  };
  const axes = {
    ...chart.axes,
    ...(is_round(chart.kind)
      ? {}
      : {
          [value_key]: hidden_axis(value_key, hidden !== undefined),
          [category_key]: hidden_axis(category_key, hidden === "both"),
        }),
    xTitle: axis_titles === "both" ? (chart.axes?.xTitle ?? AXIS_TITLE_TEXT) : undefined,
    yTitle: axis_titles === "none" ? undefined : (chart.axes?.yTitle ?? AXIS_TITLE_TEXT),
  };
  const laid_out = with_fields(chart, {
    title: title ? (chart.title ?? CHART_TITLE_TEXT) : undefined,
    legend,
    axes: compact_axes(axes),
    dataLabels: preset_labels(labels),
    dataTable:
      number === DATA_TABLE_LAYOUT && chartHasDataTable(chart.kind)
        ? { legendKeys: true }
        : undefined,
  });
  return with_preset_gridlines(laid_out, value_gridlines, category_gridlines);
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
    case "dataTable":
      return chart.dataTable !== undefined;
    case "axes":
      return chart.axes?.x?.hidden !== true || chart.axes?.y?.hidden !== true;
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
        // Excel's default parts: a pie's category and percentage, else the value.
        dataLabels: on
          ? (chart.dataLabels ??
            (is_round(chart.kind) ? { category: true, percent: true } : { value: true }))
          : undefined,
      });
    case "gridlines":
      return with_value_gridlines(chart, on);
    case "legend":
      // Excel shows a legend on the right when the box is checked.
      return with_fields(chart, { legend: on ? "right" : "none" });
    case "axes": {
      // Excel's box shows or deletes both axes.
      const axis = (key: "x" | "y") => {
        const { hidden: _hidden, ...rest } = chart.axes?.[key] ?? {};
        return on ? rest : { ...rest, hidden: true };
      };
      return with_fields(chart, {
        axes: compact_axes({ ...chart.axes, x: axis("x"), y: axis("y") }),
      });
    }
    case "dataTable":
      // Excel's box adds the table with legend keys.
      return with_fields(chart, {
        dataTable: on && chartHasDataTable(chart.kind) ? { legendKeys: true } : undefined,
      });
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
 * One Chart Style: its data labels, its legend, whether the value and the
 * category axes have major gridlines, and the chart area's fill when it is
 * not white (the darker styles draw light text over theirs).
 */
type ChartStyle = readonly [
  labels: PresetLabels,
  legend: Legend,
  valueGridlines: boolean,
  categoryGridlines: boolean,
  fill: string | null,
];

/**
 * The theme's Accent 1, which some styles fill the chart area with. Excel
 * 16.0.20625's Office 2023 theme gave #156082; Sheetwrite's default theme is
 * Office 2013, whose Accent 1 this is.
 */
const ACCENT_1 = "#4472C4";

/**
 * Excel 16.0.20625's look of each kind's Style 1 onward, read back after
 * setting `Chart.ChartStyle` to each ID (the chart-quick-layouts-and-styles
 * check). Excel shows how many styles each kind has only in its gallery, so
 * the counts in `STYLE_IDS` are Sheetwrite's.
 */
const CHART_STYLES: Readonly<Record<ChartKind, readonly ChartStyle[]>> = {
  column: [
    ["none", "bottom", true, false, null],
    [{ value: true, position: "outsideEnd" }, "top", false, true, null],
    ["none", "top", false, false, null],
    [{ value: true, position: "insideEnd" }, "top", false, false, null],
    [{ value: true, position: "insideEnd" }, "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, false, "#595959"],
    ["none", "bottom", true, false, null],
    ["none", "top", false, false, null],
    ["none", "top", true, false, null],
    ["none", "top", true, true, "#404040"],
    ["none", "top", false, true, ACCENT_1],
  ],
  bar: [
    ["none", "bottom", true, false, null],
    ["none", "top", false, false, null],
    [{ value: true, position: "insideEnd" }, "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, false, "#595959"],
    ["none", "bottom", true, false, null],
    ["none", "top", false, false, null],
    ["none", "top", true, false, null],
    ["none", "top", true, false, ACCENT_1],
    ["none", "bottom", true, false, null],
    [{ value: true, position: "center" }, "bottom", true, false, null],
  ],
  line: [
    ["none", "bottom", true, false, null],
    [{ value: true, position: "center" }, "bottom", true, false, null],
    ["none", "top", false, false, ACCENT_1],
    ["none", "bottom", false, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, false, "#595959"],
    [{ value: true, position: "center" }, "bottom", false, false, null],
    ["none", "top", true, false, null],
    ["none", "top", true, true, "#404040"],
    ["none", "top", true, true, null],
    [{ value: true, position: "center" }, "top", false, false, ACCENT_1],
    ["none", "top", false, true, null],
    ["none", "bottom", true, true, null],
    ["none", "top", true, false, null],
  ],
  area: [
    ["none", "bottom", true, false, null],
    ["none", "top", true, false, "#404040"],
    ["none", "top", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, false, "#595959"],
    [{ value: true, position: "center" }, "bottom", true, false, null],
    [{ value: true, position: "center" }, "top", false, false, ACCENT_1],
    ["none", "bottom", true, false, null],
  ],
  scatter: [
    ["none", "bottom", true, true, null],
    ["none", "top", true, true, null],
    ["none", "bottom", true, true, null],
    ["none", "top", true, true, null],
    ["none", "top", true, true, "#F2F2F2"],
    ["none", "top", true, true, "#404040"],
    ["none", "bottom", true, true, null],
    ["none", "top", true, true, ACCENT_1],
    ["none", "bottom", true, true, "#595959"],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, true, null],
    ["none", "top", false, false, null],
  ],
  pie: [
    ["none", "bottom", false, false, null],
    ["none", "top", false, false, null],
    [{ percent: true, position: "center" }, "right", false, false, null],
    ["none", "bottom", false, false, null],
    ["none", "bottom", false, false, null],
    ["none", "right", false, false, "#000000"],
    ["none", "bottom", false, false, "#595959"],
    [{ percent: true, position: "insideEnd" }, "top", false, false, null],
    [{ category: true, position: "outsideEnd" }, "none", false, false, null],
    [{ category: true, percent: true, position: "insideEnd" }, "none", false, false, ACCENT_1],
    [{ percent: true, position: "insideEnd" }, "bottom", false, false, "#000000"],
    ["none", "bottom", false, false, null],
  ],
  doughnut: [
    ["none", "bottom", false, false, null],
    ["none", "top", false, false, null],
    [{ percent: true, position: "center" }, "right", false, false, null],
    ["none", "bottom", false, false, null],
    ["none", "bottom", false, false, null],
    ["none", "right", false, false, "#000000"],
    ["none", "bottom", false, false, "#595959"],
    [{ percent: true, position: "center" }, "top", false, false, null],
    [{ category: true, position: "center" }, "none", false, false, null],
    [{ category: true, percent: true, position: "center" }, "none", false, false, ACCENT_1],
  ],
  // Styles 317 to 336, read back from Excel 16.0.20625's radar charts.
  radar: [
    ["none", "top", true, false, null],
    ["none", "top", true, false, null],
    ["none", "top", true, false, "#F2F2F2"],
    ["none", "top", true, true, "#404040"],
    ["none", "top", true, false, "#595959"],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, true, null],
    ["none", "bottom", true, false, "#595959"],
    ["none", "bottom", true, false, null],
    ["none", "bottom", false, false, ACCENT_1],
    ["none", "top", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "right", true, false, null],
    ["none", "bottom", true, false, null],
    ["none", "bottom", true, false, null],
  ],
};

/**
 * Each kind's Office chart style ID of Style 1 and its number of styles;
 * Style N has the ID of Style 1 plus N − 1. The IDs of Style 1 are Excel
 * 16.0.20625's; [INFERENCE] the counts are not yet checked in its gallery.
 */
const STYLE_IDS: Readonly<Record<ChartKind, readonly [first: number, count: number]>> = {
  column: [201, 14],
  bar: [216, 13],
  line: [227, 15],
  area: [276, 11],
  pie: [251, 12],
  doughnut: [251, 10],
  scatter: [240, 13],
  radar: [317, 20],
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

/** Chart Design › Chart Styles › Style `number` (from 1). */
export function applyChartStyle(chart: ChartDefinition, number: number): ChartDefinition {
  const [first, count] = STYLE_IDS[chart.kind];
  const style = CHART_STYLES[chart.kind][number - 1];
  if (style === undefined || number > count) return chart;
  const [labels, legend, value_gridlines, category_gridlines, fill] = style;
  const styled = with_fields(chart, {
    style: first + number - 1,
    legend,
    dataLabels: preset_labels(labels),
    chartArea: fill === null ? undefined : { fill, line: { color: "none" } },
  });
  return with_preset_gridlines(styled, value_gridlines, category_gridlines);
}
