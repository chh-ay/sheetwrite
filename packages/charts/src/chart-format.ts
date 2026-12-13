import type {
  ChartAxis,
  ChartDash,
  ChartDataLabels,
  ChartLine,
  ChartLineCap,
  ChartLineCompound,
  ChartMarkerSymbol,
  ChartSeriesView,
  ReadonlyChartDefinition,
} from "@sheetwrite/core";
import { formatNumber } from "@sheetwrite/core";
import { chartCssColor, chartPaletteCss } from "@sheetwrite/core/codec";

import type { SvgAttributes } from "./svg-dom.js";

/** Format pane widths are in points; a CSS pixel is 3/4 of a point. */
export const POINTS_TO_PIXELS = 4 / 3;
/** DrawingML's preset dashes, in multiples of the line width. */
const DASH_PATTERNS: Readonly<Record<ChartDash, readonly number[]>> = {
  solid: [],
  roundDot: [1, 1],
  squareDot: [3, 1],
  dash: [4, 3],
  dashDot: [4, 3, 1, 3],
  longDash: [8, 3],
  longDashDot: [8, 3, 1, 3],
  longDashDotDot: [8, 3, 1, 3, 1, 3],
};
/** Excel joins the parts of a data label with a comma and a space. */
const LABEL_SEPARATOR = ", ";
const PERCENT_FORMAT = "0%";
/** Excel's minor unit is a fifth of the major unit. */
export const MINOR_STEPS = 5;

type ReadonlyLine = Readonly<ChartLine>;

/** The automatic CSS color of series (or pie slice) `index`: the chart's palette, or the theme's chart colors. */
export function seriesColor(chart: ReadonlyChartDefinition, index: number): string {
  return chartPaletteCss(chart.colors, index);
}

/**
 * Stroke attributes of a Format pane line. `automatic` is the stroke without
 * a line color, and `width` the width in pixels without a line width; with
 * neither a line nor an automatic stroke, there are none.
 */
export function strokeAttributes(
  line: ReadonlyLine | undefined,
  automatic: string | null,
  width?: number,
): SvgAttributes {
  const color = line?.color === undefined ? automatic : chartCssColor(line.color);
  if (color === null) return {};
  if (color === "none") return { stroke: "none" };
  const pixels = line?.width === undefined ? width : line.width * POINTS_TO_PIXELS;
  const pattern = line?.dash === undefined ? [] : DASH_PATTERNS[line.dash];
  return {
    stroke: color,
    ...(pixels === undefined ? {} : { "stroke-width": pixels }),
    ...(pattern.length === 0
      ? {}
      : { "stroke-dasharray": pattern.map((share) => share * (pixels ?? 1)).join(" ") }),
    ...(line?.cap === undefined ? {} : { "stroke-linecap": LINE_CAPS[line.cap] }),
    ...(line?.join === undefined ? {} : { "stroke-linejoin": line.join }),
  };
}

/** SVG's names for the Format pane's Cap types. */
const LINE_CAPS: Readonly<Record<ChartLineCap, string>> = {
  flat: "butt",
  square: "square",
  round: "round",
};

/**
 * The strokes of a Compound type, as offsets across the line and widths, each
 * a share of the line's width: Double is two thirds apart, Triple three
 * fifths, and Thick Thin and Thin Thick a half and a quarter with a quarter
 * between them, as DrawingML lays out `cmpd`.
 */
export const COMPOUND_STROKES: Readonly<
  Record<ChartLineCompound, ReadonlyArray<{ readonly offset: number; readonly width: number }>>
> = {
  single: [{ offset: 0, width: 1 }],
  double: [
    { offset: -1 / 3, width: 1 / 3 },
    { offset: 1 / 3, width: 1 / 3 },
  ],
  triple: [
    { offset: -2 / 5, width: 1 / 5 },
    { offset: 0, width: 1 / 5 },
    { offset: 2 / 5, width: 1 / 5 },
  ],
  thickThin: [
    { offset: -1 / 4, width: 1 / 2 },
    { offset: 3 / 8, width: 1 / 4 },
  ],
  thinThick: [
    { offset: -3 / 8, width: 1 / 4 },
    { offset: 1 / 4, width: 1 / 2 },
  ],
};

/** Fill and stroke attributes of a chart or plot area, or null when it has no format. */
export function areaAttributes(
  shape: { readonly fill?: string; readonly line?: ReadonlyLine } | undefined,
): SvgAttributes | null {
  if (shape === undefined) return null;
  return {
    fill: shape.fill === undefined ? "none" : chartCssColor(shape.fill),
    ...strokeAttributes(shape.line, null, 1),
  };
}

/** Marker symbols drawn with a stroke instead of a fill. */
const STROKED_SYMBOLS: ReadonlySet<ChartMarkerSymbol> = new Set(["x", "star", "plus"]);

export function isStrokedSymbol(symbol: ChartMarkerSymbol): boolean {
  return STROKED_SYMBOLS.has(symbol);
}

/** The path of one marker of `symbol` at `x`, `y`, `size` pixels across. */
export function markerPath(symbol: ChartMarkerSymbol, x: number, y: number, size: number): string {
  const half = size / 2;
  switch (symbol) {
    case "square":
      return `M${x - half} ${y - half}h${size}v${size}h${-size}Z`;
    case "diamond":
      return `M${x} ${y - half}L${x + half} ${y}L${x} ${y + half}L${x - half} ${y}Z`;
    case "triangle":
      return `M${x} ${y - half}L${x + half} ${y + half}L${x - half} ${y + half}Z`;
    case "x":
      return `M${x - half} ${y - half}L${x + half} ${y + half}M${x + half} ${y - half}L${x - half} ${y + half}`;
    case "star":
      return `${markerPath("x", x, y, size)}M${x} ${y - half}L${x} ${y + half}`;
    case "dash":
      // A filled bar as wide as the marker and a quarter as tall, as Excel draws it.
      return `M${x - half} ${y - size / 8}h${size}v${size / 4}h${-size}Z`;
    case "plus":
      return `M${x - half} ${y}L${x + half} ${y}M${x} ${y - half}L${x} ${y + half}`;
    case "dot":
      return markerPath("circle", x, y, half);
    default: {
      const radius = half;
      return `M${x - radius} ${y}a${radius} ${radius} 0 1 0 ${size} 0a${radius} ${radius} 0 1 0 ${-size} 0Z`;
    }
  }
}

/** The data labels a series shows: its own, else the chart's. */
export function seriesLabels(
  chart: ReadonlyChartDefinition,
  index: number,
): Readonly<ChartDataLabels> | undefined {
  return chart.series[index]?.dataLabels ?? chart.dataLabels;
}

/** Whether `labels` shows any part, so it draws text. */
export function showsLabels(labels: Readonly<ChartDataLabels> | undefined): boolean {
  return Boolean(
    labels && (labels.value || labels.category || labels.seriesName || labels.percent),
  );
}

/**
 * The text of the label of point `index`, its parts in Excel's order: series
 * name, category name, value and percentage. `share` is the point's share of
 * a pie.
 */
export function labelText(
  labels: Readonly<ChartDataLabels>,
  series: ChartSeriesView,
  index: number,
  category: string,
  share: number | null,
): string {
  const parts: string[] = [];
  if (labels.seriesName) parts.push(series.name);
  if (labels.category) parts.push(category);
  const value = series.values[index];
  if (labels.value && value !== null && value !== undefined) {
    const format = labels.numberFormat ?? series.numberFormats[index] ?? undefined;
    parts.push(formatNumber(value, format, series.numberLocale ?? undefined));
  }
  if (labels.percent && share !== null) parts.push(formatNumber(share, PERCENT_FORMAT));
  return parts.join(LABEL_SEPARATOR);
}

/** The axis format of the value axis: `y`, or `x` for a bar chart. */
export function valueAxisFormat(chart: ReadonlyChartDefinition): Readonly<ChartAxis> | undefined {
  return chart.kind === "bar" ? chart.axes?.x : chart.axes?.y;
}

/** The axis format of the category axis, or of a scatter chart's X axis. */
export function categoryAxisFormat(
  chart: ReadonlyChartDefinition,
): Readonly<ChartAxis> | undefined {
  return chart.kind === "bar" ? chart.axes?.y : chart.axes?.x;
}
