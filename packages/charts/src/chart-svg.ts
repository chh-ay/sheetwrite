import {
  type ChartAxis,
  type ChartKind,
  type ChartMarker,
  type ChartSeries,
  type ChartSeriesView,
  type ChartText,
  type ChartView,
  formatNumber,
  type ReadonlyChartDefinition,
} from "@sheetwrite/core";
import {
  CHART_AUTOMATIC_AXIS_TITLE_POINTS as AXIS_TITLE_POINTS,
  CHART_AUTOMATIC_GAP_WIDTH,
  CHART_AUTOMATIC_HOLE_SIZE,
  CHART_AUTOMATIC_LEGEND,
  CHART_AUTOMATIC_LINE_POINTS,
  CHART_AUTOMATIC_MARKER_BORDER_POINTS,
  CHART_AUTOMATIC_MARKER_POINTS,
  CHART_AUTOMATIC_OVERLAP,
  CHART_AUTOMATIC_SLICE_BORDER_POINTS,
  CHART_AUTOMATIC_STACKED_GAP_WIDTH,
  CHART_AUTOMATIC_STACKED_OVERLAP,
  CHART_AUTOMATIC_TEXT_POINTS as TEXT_POINTS,
  CHART_AUTOMATIC_TITLE_POINTS as TITLE_POINTS,
  chartCssColor,
  type ChartPlot,
  chartPlots,
  chartLegendOrder,
  chartSeriesKind,
  setChartThemeColors,
} from "@sheetwrite/core/codec";

import {
  areaAttributes,
  categoryAxisFormat,
  COMPOUND_STROKES,
  isStrokedSymbol,
  labelText,
  markerPath,
  MINOR_STEPS,
  POINTS_TO_PIXELS,
  seriesColor,
  seriesLabels,
  showsLabels,
  strokeAttributes,
  valueAxisFormat,
} from "./chart-format.js";
import type { ChartSize, ChartSvgOptions } from "./chart-svg-options.js";
import { type DateSlots, dateSlots } from "./date-axis.js";
import { type SvgAttributes, SvgBuilder } from "./svg-dom.js";
import { thinToPixels } from "./thin.js";
import { boundedTickScale, type TickScale, tickScale } from "./ticks.js";

/** Excel's chart text is Text 1 at 65%: #595959 on white, which a chart outside a grid draws. */
const TEXT_COLOR = "var(--sheetwrite-color-text-secondary, #595959)";
const BACKGROUND_COLOR = "var(--sheetwrite-bg)";
const GRID_LINE_COLOR = "var(--sheetwrite-grid-line)";
/** Excel's chart area border: a 0.75 pt line in the gridlines' grey. */
const CHART_AREA_BORDER_WIDTH = 1;

const FONT_SIZE = TEXT_POINTS * POINTS_TO_PIXELS;
/** A line of text takes this multiple of its font size. */
const LINE_SPACING = 1.4;
const LINE_HEIGHT = Math.round(FONT_SIZE * LINE_SPACING);
/** Average glyph width as a share of the font size. The SVG is often detached, so text cannot be measured. */
const GLYPH_WIDTH_RATIO = 0.6;
const ELLIPSIS = "…";

const OUTER_PADDING = 8;
const AXIS_LABEL_GAP = 4;
/**
 * Smallest pixel distance between automatic value ticks on a horizontal axis.
 * Excel 16.0.20625 keeps 43.2 px and refuses 41.8 px across its plot, which
 * is about 13 px narrower than Sheetwrite's at the same chart width; 44 px
 * gives Excel's step at every width from 240 to 720 px.
 */
const HORIZONTAL_TICK_SPACING = 44;
/** Smallest pixel distance between automatic value ticks on a vertical axis. */
const VERTICAL_TICK_SPACING = 18;
/** Excel draws at most this many automatic major units along a value axis. */
const MAX_AUTOMATIC_STEPS = 12;
/**
 * Smallest pixel distance between a radar's automatic value ticks along its
 * radius. Excel 16.0.20625 steps a maximum of 8 by 1 on a web of radius 133
 * px (Insert › Chart's size) and by 2 on one of 108 px.
 */
const RADAR_TICK_SPACING = 15;
/** Below this plot size in pixels, axes and marks cannot be read, so they are not drawn. */
const MIN_PLOT_SIZE = 8;
/** Category labels of a bar chart take at most this share of the width; rotated labels, of the height. */
const CATEGORY_LABEL_MAX_SHARE = 0.3;
/** Lines an outer category label wraps onto before it ends with an ellipsis. */
const MAX_GROUP_LABEL_LINES = 3;

const LINE_WIDTH = CHART_AUTOMATIC_LINE_POINTS * POINTS_TO_PIXELS;
const POINT_RADIUS = 3;
/** A smoothed line's control points sit a sixth of the neighbouring chord from their point. */
const SMOOTH_SHARE = 6;
/** Points per curve segment when a smoothed line is offset for a Compound type. */
const CURVE_STEPS = 16;
/**
 * Pixels Excel's plot area leaves around a pie or doughnut inside the space
 * the title and legend leave, measured from Excel 16.0.20625's pictures.
 */
const PIE_MARGIN = 13;
/**
 * Pixels more Excel leaves when data labels may sit outside the slices (Best
 * Fit, the default, and Outside End), measured as for `PIE_MARGIN`.
 */
const PIE_LABEL_ROOM = 14;
/** Doughnut Hole Size is a percentage of the radius. */
const PERCENT_SCALE = 100;
/** Pie labels sit at this share of the radius. */
const PIE_LABEL_RADIUS_SHARE = 0.65;
/** Inside End pie labels sit at this share of the radius, near the rim. */
const INSIDE_END_SHARE = 0.8;
/** A slice narrower than this angle in radians gets no label, because the label would not fit. */
const MIN_LABELED_SLICE_ANGLE = 0.3;
/**
 * How close to straight up, down or sideways a radar spoke is for its
 * category label to center on it, as the sine or cosine of its angle.
 */
const RADAR_LABEL_ALIGN = 0.01;
/** A 100% stacked chart's value axis reads as percentages. */
const PERCENT_FORMAT = "0%";
/** The kinds with Stacked and 100% Stacked types. */
const STACKING_KINDS: Readonly<Partial<Record<ChartKind, true>>> = {
  column: true,
  bar: true,
  line: true,
  area: true,
};
/** Bars and areas grow from zero, so the value axis they read always contains it. */
const GROWS_FROM_ZERO: Readonly<Partial<Record<ChartKind, true>>> = {
  column: true,
  bar: true,
  area: true,
};

// Excel's legend, measured from its pictures: 7 px square keys, 28 px line
// keys, entries 10 px apart, and rows 22 px apart for 9 pt text; rows grow
// with a larger font.
const LEGEND_ROW_HEIGHT = 22;
const LEGEND_SWATCH_SIZE = 7;
const LEGEND_LINE_KEY_WIDTH = 28;
const LEGEND_SWATCH_GAP = 3;
const LEGEND_ITEM_GAP = 10;
const LEGEND_MAX_SHARE = 0.35;
const MAX_LEGEND_ROWS = 3;

const TRUNCATED_NOTE = "Not all points are shown: a source has more cells than a chart can draw.";
const REFERENCE_ERROR_NOTE = "#REF!: a source range was deleted.";

const KIND_NAMES: Readonly<Record<ChartKind, string>> = {
  column: "Column",
  bar: "Bar",
  line: "Line",
  area: "Area",
  pie: "Pie",
  doughnut: "Doughnut",
  scatter: "Scatter",
  radar: "Radar",
};

interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

interface LegendEntry {
  label: string;
  color: string;
  /** The series index, or the slice index on a pie. */
  index: number;
}

/** A chart element's text: its font size and line height in pixels, and the attributes that draw it. */
interface TextStyle {
  readonly size: number;
  readonly line: number;
  readonly attributes: SvgAttributes;
}

/** The text of each chart element: its own font, then the chart's, then Excel's defaults. */
interface ChartTexts {
  readonly title: TextStyle;
  readonly axisTitle: TextStyle;
  readonly value: TextStyle;
  readonly category: TextStyle;
  readonly legend: TextStyle;
  readonly labels: TextStyle;
  /** The data table's text. */
  readonly table: TextStyle;
}

interface DrawContext {
  svg: SvgBuilder;
  root: SVGSVGElement;
  view: ChartView;
  text: ChartTexts;
}

/** The style of text in `fonts`, the first that sets each field winning, at `points` without a size. */
function text_style(points: number, ...fonts: (Readonly<ChartText> | undefined)[]): TextStyle {
  const size = (fonts.find((font) => font?.size !== undefined)?.size ?? points) * POINTS_TO_PIXELS;
  const color = fonts.find((font) => font?.color !== undefined)?.color;
  const bold = fonts.find((font) => font?.bold !== undefined)?.bold === true;
  const italic = fonts.find((font) => font?.italic !== undefined)?.italic === true;
  return {
    size,
    line: Math.round(size * LINE_SPACING),
    attributes: {
      "font-size": size,
      ...(color === undefined ? {} : { fill: chartCssColor(color) }),
      ...(bold ? { "font-weight": "bold" } : {}),
      ...(italic ? { "font-style": "italic" } : {}),
    },
  };
}

function chart_texts(chart: ReadonlyChartDefinition): ChartTexts {
  const base = chart.text;
  return {
    title: text_style(TITLE_POINTS, chart.titleText, base),
    axisTitle: text_style(AXIS_TITLE_POINTS, base),
    value: text_style(TEXT_POINTS, valueAxisFormat(chart)?.text, base),
    category: text_style(TEXT_POINTS, categoryAxisFormat(chart)?.text, base),
    legend: text_style(TEXT_POINTS, chart.legendText, base),
    labels: text_style(TEXT_POINTS, chart.dataLabels?.text, base),
    table: text_style(TEXT_POINTS, base),
  };
}

/** One numeric axis mapped onto a pixel interval; `start` is the pixel of `scale.min`. */
interface Axis {
  scale: TickScale;
  start: number;
  end: number;
}

/** Data labels sit this many pixels from their point or bar end. */
const LABEL_OFFSET = 4;

/**
 * Whether series `index` of `chart` draws a line, so its color is the line's:
 * a line or scatter series, and a radar's unless the radar is filled.
 */
function draws_line(chart: ReadonlyChartDefinition, index: number): boolean {
  const kind = chartSeriesKind(chart, index);
  return kind === "line" || kind === "scatter" || (kind === "radar" && chart.radarFilled !== true);
}

/** The color a series shows in the legend: its fill, or its line's color for a line. */
function swatch_color(chart: ReadonlyChartDefinition, index: number): string {
  const format = chart.series[index];
  const own = draws_line(chart, index) ? format?.line?.color : format?.fill;
  return own === undefined || own === "none" ? seriesColor(chart, index) : chartCssColor(own);
}

function text_width(text: string, font_size = FONT_SIZE): number {
  return text.length * font_size * GLYPH_WIDTH_RATIO;
}

/** Shortens `text` with an ellipsis so its estimated width fits `max_width`. */
function fit_text(text: string, max_width: number, font_size = FONT_SIZE): string {
  if (text_width(text, font_size) <= max_width) return text;

  const characters = Math.floor(max_width / (font_size * GLYPH_WIDTH_RATIO)) - 1;
  return characters < 1 ? "" : `${text.slice(0, characters)}${ELLIPSIS}`;
}

function axis_pixel(axis: Axis, value: number): number {
  const span = axis.scale.max - axis.scale.min;
  return axis.start + ((value - axis.scale.min) / span) * (axis.end - axis.start);
}

function format_value(value: number, format: string | null, locale: string | null): string {
  return formatNumber(value, format ?? undefined, locale ?? undefined);
}

function category_text(
  category: string | number | boolean | null | undefined,
  format: string | null,
  locale: string | null,
): string {
  if (category === null || category === undefined) return "";
  if (typeof category === "number") return format_value(category, format, locale);
  if (typeof category === "boolean") return category ? "TRUE" : "FALSE";
  return category;
}

function point_count(series: readonly ChartSeriesView[]): number {
  return series.reduce((count, entry) => Math.max(count, entry.values.length), 0);
}

/**
 * One label for each category, from the first series that has categories;
 * 1, 2, 3… otherwise, as in Excel. With category levels, each label is the
 * text of its levels from the outside in, joined by spaces: an outer label
 * shows at the first category of its group, as Excel's one-row labels do.
 */
function category_labels(series: readonly ChartSeriesView[], count: number): string[] {
  const source = series.find((entry) => entry.categories.length > 0);
  const labels: string[] = [];

  for (let index = 0; index < count; index += 1) {
    if (!source || index >= source.categories.length) {
      labels.push(String(index + 1));
      continue;
    }

    const locale = source.numberLocale;
    let label = "";
    for (const level of source.categoryLevels) {
      const text = category_text(level.labels[index], level.formats[index] ?? null, locale);
      if (text !== "") label += `${text} `;
    }
    labels.push(
      label +
        category_text(source.categories[index], source.categoryFormats[index] ?? null, locale),
    );
  }

  return labels;
}

/**
 * The value axis format: the first series' format, as Excel's "linked to
 * source" axis uses the first series. A General first series keeps General
 * ticks even when a later series has a format.
 */
function value_axis_format(series: readonly ChartSeriesView[]): {
  format: string | null;
  locale: string | null;
} {
  const first = series[0];
  return {
    format: first?.numberFormats.find((code) => code !== null) ?? null,
    locale: first?.numberLocale ?? null,
  };
}

function value_range(series: ReadonlyArray<{ readonly values: ReadonlyArray<number | null> }>): {
  min: number;
  max: number;
} {
  let min = Number.POSITIVE_INFINITY;
  let max = Number.NEGATIVE_INFINITY;

  for (const entry of series) {
    for (const value of entry.values) {
      if (value === null || !Number.isFinite(value)) continue;
      if (value < min) min = value;
      if (value > max) max = value;
    }
  }

  return { min, max };
}

/** A stacked chart's points: where each point of each series starts and ends; null for a gap. */
interface Stacks {
  bases: Array<Array<number | null>>;
  tops: Array<Array<number | null>>;
}

/**
 * Each series stacked on the ones before it, as Excel's Stacked types draw
 * them: bars stack positive and negative values apart, lines and areas keep
 * one running total, and an area counts a blank as zero. `percent` scales
 * each category to the sum of its values' sizes, as 100% Stacked does.
 */
function stack_values(
  series: readonly ChartSeriesView[],
  kind: ChartKind,
  percent: boolean,
): Stacks {
  const count = point_count(series);
  const bars = kind === "column" || kind === "bar";
  const totals = new Float64Array(count);
  if (percent) {
    for (const entry of series) {
      for (let index = 0; index < count; index += 1) {
        totals[index] = (totals[index] ?? 0) + Math.abs(entry.values[index] ?? 0);
      }
    }
  }
  const above = new Float64Array(count);
  const below = new Float64Array(count);
  const stacks: Stacks = { bases: [], tops: [] };
  for (const entry of series) {
    const bases: Array<number | null> = [];
    const tops: Array<number | null> = [];
    for (let index = 0; index < count; index += 1) {
      const raw = entry.values[index] ?? null;
      if (raw === null && kind !== "area") {
        bases.push(null);
        tops.push(null);
        continue;
      }
      const total = totals[index] ?? 0;
      const value = percent ? (total === 0 ? 0 : (raw ?? 0) / total) : (raw ?? 0);
      const negative = bars && value < 0;
      const base = (negative ? below[index] : above[index]) ?? 0;
      if (negative) below[index] = base + value;
      else above[index] = base + value;
      bases.push(base);
      tops.push(base + value);
    }
    stacks.bases.push(bases);
    stacks.tops.push(tops);
  }
  return stacks;
}

/** A plot of a cartesian chart, as `chartPlots` gives it, with its stacked values. */
interface DrawnPlot extends ChartPlot {
  /** Each member's stacked values, in the order of `members`; null when the plot does not stack. */
  readonly stacks: Stacks | null;
}

/**
 * The plots of `view`'s chart, each stacked when it is Stacked or 100%
 * Stacked. A pivot chart's series, which the chart does not list, are all
 * in its one plot. With the secondary vertical axis deleted, Excel plots
 * the secondary plots on the primary axis, which then spans their values too.
 */
function drawn_plots(view: ChartView): DrawnPlot[] {
  const { chart, series } = view;
  const plots = chartPlots({
    kind: chart.kind,
    grouping: chart.grouping,
    series: series.map((_, index) => chart.series[index] ?? {}),
  });
  const secondary_deleted = chart.axes?.y2?.hidden === true;
  return plots.map((plot) => {
    const stacked = plot.grouping !== undefined && STACKING_KINDS[plot.kind] === true;
    const members = plot.members.flatMap((index) => series[index] ?? []);
    const percent = plot.grouping === "percentStacked";
    return {
      ...plot,
      secondary: plot.secondary && !secondary_deleted,
      stacks: stacked ? stack_values(members, plot.kind, percent) : null,
    };
  });
}

/** A value axis's automatic extent and format, from the plots that read it. */
interface ValueScale {
  min: number;
  max: number;
  bounds: Readonly<ChartAxis>;
  label: (tick: number) => string;
}

/**
 * The value axis that `plots` read, under its Format Axis options `format`.
 * Bars and areas grow from zero, so their axis always contains it. A 100%
 * Stacked plot's axis reads percentages and ends at 100%; its minimum stays
 * automatic, below zero with negative values, as in Excel.
 */
function value_scale(
  plots: readonly DrawnPlot[],
  series: readonly ChartSeriesView[],
  format: Readonly<ChartAxis>,
): ValueScale {
  const plotted = plots.flatMap((plot) =>
    plot.stacks
      ? plot.stacks.tops.map((values) => ({ values }))
      : plot.members.flatMap((index) => series[index] ?? []),
  );
  const range = value_range(plotted);
  const from_zero = plots.some((plot) => GROWS_FROM_ZERO[plot.kind] === true);
  const percent = plots.some((plot) => plot.stacks !== null && plot.grouping === "percentStacked");
  const source = value_axis_format(
    plots.flatMap((plot) => plot.members.flatMap((index) => series[index] ?? [])),
  );
  const code = format.numberFormat ?? (percent ? PERCENT_FORMAT : source.format);
  return {
    min: from_zero ? Math.min(0, range.min) : range.min,
    max: from_zero ? Math.max(0, range.max) : range.max,
    bounds: percent && range.max > 0 ? { ...format, max: format.max ?? 1 } : format,
    label: (tick) => format_value(tick, code, source.locale),
  };
}

/** The tick count that keeps ticks at least `spacing` pixels apart. */
function max_tick_count(length: number, spacing: number): number {
  return Math.max(1, Math.floor(length / spacing));
}

/** The tick scale of a value axis with the label of each tick. */
interface ValueTicks {
  scale: TickScale;
  labels: string[];
  /** Estimated width of the widest label. */
  widest: number;
}

function value_ticks(
  scale: TickScale,
  label: (tick: number) => string,
  font_size: number,
): ValueTicks {
  const labels = scale.ticks.map(label);
  return {
    scale,
    labels,
    widest: Math.max(0, ...labels.map((text) => text_width(text, font_size))),
  };
}

/**
 * Excel's automatic ticks on a value axis: the smallest rounded step that
 * leaves the axis's tick spacing between ticks, in at most
 * `MAX_AUTOMATIC_STEPS` steps. The labels of a `horizontal` axis sit side by
 * side, centered on their ticks, so its ticks are also at least the widest
 * label apart. `axis_length` is the length of the axis once the widest label
 * is known, because an end label can need room past the plot. `bounds` are
 * Format Axis's Bounds and Major unit, which win over the rounded ticks.
 * Labels are `font_size` pixels.
 */
function value_axis_ticks(
  min: number,
  max: number,
  label: (tick: number) => string,
  axis_length: (widest: number) => number,
  horizontal: boolean,
  bounds: Parameters<typeof boundedTickScale>[1],
  font_size: number,
): ValueTicks {
  const spacing = horizontal ? HORIZONTAL_TICK_SPACING : VERTICAL_TICK_SPACING;
  let max_ticks = Math.min(MAX_AUTOMATIC_STEPS, max_tick_count(axis_length(0), spacing));
  for (;;) {
    const scale = boundedTickScale(tickScale(min, max, max_ticks, true), bounds, max_ticks);
    const ticks = value_ticks(scale, label, font_size);
    const steps = ticks.scale.ticks.length - 1;
    const pitch = axis_length(ticks.widest) / Math.max(1, steps);
    const room = horizontal ? ticks.widest + AXIS_LABEL_GAP : 0;
    const fits = steps <= MAX_AUTOMATIC_STEPS && pitch >= Math.max(spacing, room);
    if (max_ticks <= 1 || steps <= 1 || bounds.majorUnit !== undefined || fits) return ticks;
    // Fewer steps than this scale has, so the step grows and the loop ends.
    max_ticks = Math.min(max_ticks, steps) - 1;
  }
}

/**
 * Draw every n-th tick label so labels that take `extent` pixels along the
 * axis do not overlap; 1 when all fit. Ticks are evenly spaced.
 */
function label_stride(axis: Axis, extent: number): number {
  const steps = axis.scale.ticks.length - 1;
  if (steps < 1) return 1;
  const pitch = Math.abs(axis.end - axis.start) / steps;
  return Math.max(1, Math.ceil(extent / pitch));
}

function chart_name(view: ChartView): string {
  const kind = `${KIND_NAMES[view.chart.kind]} chart`;
  return view.chart.title ? `${view.chart.title} (${kind})` : kind;
}

function chart_description(view: ChartView): string {
  if (view.series.length === 0) return "No series.";

  const parts = view.series.map((entry) => {
    const unit = entry.values.length === 1 ? "point" : "points";
    return `${entry.name} (${entry.values.length} ${unit})`;
  });
  return `Series: ${parts.join(", ")}.`;
}

function chart_notes(view: ChartView): string[] {
  const notes: string[] = [];
  if (view.series.some((entry) => entry.truncated)) notes.push(TRUNCATED_NOTE);
  if (view.series.some((entry) => entry.referenceError)) notes.push(REFERENCE_ERROR_NOTE);
  return notes;
}

function is_round(kind: ChartKind): boolean {
  return kind === "pie" || kind === "doughnut";
}

/**
 * The legend's entries in Excel's order: series order, bottom up on a
 * clustered bar chart as its bars run, and at the side of a stacked column,
 * line or area chart as its series stack, without deleted entries. A pie
 * names its slices.
 */
function legend_entries(view: ChartView): LegendEntry[] {
  const { chart } = view;
  const deleted = new Set(chart.deletedLegendEntries);
  if (!is_round(chart.kind)) {
    return chartLegendOrder(chart, view.series.length)
      .map((index) => ({
        label: view.series[index]?.name ?? "",
        color: swatch_color(chart, index),
        index,
      }))
      .filter((entry) => !deleted.has(entry.index));
  }

  // A pie shows one series, so its legend names the slices.
  const first = view.series[0];
  if (!first) return [];
  const labels = category_labels([first], first.values.length);
  return labels
    .map((label, index) => ({ label, color: seriesColor(chart, index), index }))
    .filter((entry) => !deleted.has(entry.index));
}

function draw_title(context: DrawContext, box: Box): Box {
  const title = context.view.chart.title;
  if (!title) return box;

  const style = context.text.title;
  const width = box.right - box.left;
  context.svg.text(
    fit_text(title, width, style.size),
    {
      class: "sheetwrite-chart-title",
      x: box.left + width / 2,
      y: box.top + style.size,
      "text-anchor": "middle",
      ...style.attributes,
    },
    context.root,
  );
  return { ...box, top: box.top + style.line };
}

function draw_notes(context: DrawContext, box: Box): Box {
  const notes = chart_notes(context.view);
  let bottom = box.bottom;

  // The last note sits at the bottom edge, so draw upward from it.
  for (const note of notes.toReversed()) {
    context.svg.text(
      fit_text(note, box.right - box.left),
      {
        class: "sheetwrite-chart-note",
        x: box.left,
        y: bottom - AXIS_LABEL_GAP,
        "font-size": FONT_SIZE,
        "font-style": "italic",
      },
      context.root,
    );
    bottom -= LINE_HEIGHT;
  }

  return { ...box, bottom };
}

/** Whether `entry`'s legend key has a line: every line or radar line series, and a scatter series with one. */
function legend_key_has_line(chart: ReadonlyChartDefinition, entry: LegendEntry): boolean {
  if (chartSeriesKind(chart, entry.index) !== "scatter") return draws_line(chart, entry.index);
  const line = chart.series[entry.index]?.line;
  return line !== undefined && line.color !== "none";
}

function legend_marker_size(marker: { readonly size?: number } | undefined): number {
  return Math.min(
    (marker?.size ?? CHART_AUTOMATIC_MARKER_POINTS) * POINTS_TO_PIXELS,
    LEGEND_ROW_HEIGHT,
  );
}

/** The width of `entry`'s legend key: a line, else a square or a marker. */
function legend_key_width(chart: ReadonlyChartDefinition, entry: LegendEntry): number {
  if (!draws_line(chart, entry.index)) return LEGEND_SWATCH_SIZE;
  if (legend_key_has_line(chart, entry)) return LEGEND_LINE_KEY_WIDTH;
  return legend_marker_size(chart.series[entry.index]?.marker);
}

/**
 * Excel's legend key: a filled square for columns, bars, areas and slices; a
 * line with the series's marker for a line series; the marker, with its line
 * when it has one, for a scatter series.
 */
function draw_legend_key(
  context: DrawContext,
  parent: Element,
  entry: LegendEntry,
  x: number,
  center_y: number,
): void {
  const { chart } = context.view;
  if (!draws_line(chart, entry.index)) {
    context.svg.element(
      "rect",
      {
        class: "sheetwrite-chart-legend-key",
        x,
        y: center_y - LEGEND_SWATCH_SIZE / 2,
        width: LEGEND_SWATCH_SIZE,
        height: LEGEND_SWATCH_SIZE,
        fill: entry.color,
      },
      parent,
    );
    return;
  }
  const series = chart.series[entry.index];
  const width = legend_key_width(chart, entry);
  if (legend_key_has_line(chart, entry)) {
    // The key's line is drawn as the series's line is: its width, dash and Compound type.
    const key_line = [
      [x, center_y],
      [x + width, center_y],
    ] as const;
    const straight = series === undefined ? undefined : { ...series, smooth: false };
    draw_series_line(
      context,
      parent,
      key_line,
      straight,
      entry.color,
      "sheetwrite-chart-legend-key",
    );
  }
  // A line series without markers shows none; a scatter series draws its automatic marker.
  const marker = series?.marker ?? (chart.kind === "scatter" ? {} : undefined);
  if (marker !== undefined && marker.symbol !== "none") {
    draw_markers(
      context,
      parent,
      { ...marker, size: legend_marker_size(marker) / POINTS_TO_PIXELS },
      entry.color,
      [[x + width / 2, center_y]],
      "sheetwrite-chart-legend-key",
    );
  }
}

function draw_legend_item(
  context: DrawContext,
  parent: Element,
  entry: LegendEntry,
  x: number,
  center_y: number,
  max_width: number,
): void {
  const item = context.svg.element("g", { class: "sheetwrite-chart-legend-item" }, parent);
  draw_legend_key(context, item, entry, x, center_y);
  const key_width = legend_key_width(context.view.chart, entry) + LEGEND_SWATCH_GAP;
  const style = context.text.legend;
  // A label that fit the width the layout measured keeps its text: taking the
  // key off that width again can leave a hair less than the label's own width.
  const fits = legend_item_width(context, entry) <= max_width;
  context.svg.text(
    fits ? entry.label : fit_text(entry.label, max_width - key_width, style.size),
    {
      x: x + key_width,
      y: center_y,
      "dominant-baseline": "central",
      ...style.attributes,
    },
    item,
  );
}

function legend_item_width(context: DrawContext, entry: LegendEntry): number {
  const key = legend_key_width(context.view.chart, entry) + LEGEND_SWATCH_GAP;
  return key + text_width(entry.label, context.text.legend.size);
}

/** The height of a legend row: Excel's rows, grown in step with a larger font. */
function legend_row_height(context: DrawContext): number {
  return Math.round((LEGEND_ROW_HEIGHT * context.text.legend.size) / FONT_SIZE);
}

/** A legend on the left or the right, centred down the side; Top Right sits at the top. */
function draw_side_legend(
  context: DrawContext,
  entries: readonly LegendEntry[],
  side: "left" | "right" | "topRight",
  box: Box,
): Box {
  const widest = Math.max(...entries.map((entry) => legend_item_width(context, entry)));
  const width = Math.min(widest, (box.right - box.left) * LEGEND_MAX_SHARE);
  const row = legend_row_height(context);
  const rows = Math.max(1, Math.floor((box.bottom - box.top) / row));
  const fitting = entries.slice(0, rows);
  const legend = context.svg.element(
    "g",
    { class: "sheetwrite-chart-legend", "data-placement": side },
    context.root,
  );
  const x = side === "left" ? box.left : box.right - width;
  const height = fitting.length * row;
  const top = side === "topRight" ? box.top : (box.top + box.bottom - height) / 2;

  fitting.forEach((entry, index) => {
    const center_y = top + (index + 0.5) * row;
    draw_legend_item(context, legend, entry, x, center_y, width);
  });

  // Top Right sits above the plot, which keeps the chart's width, as Excel draws it.
  if (side === "topRight") return { ...box, top: top + height + AXIS_LABEL_GAP };
  return side === "left"
    ? { ...box, left: x + width + LEGEND_ITEM_GAP }
    : { ...box, right: x - LEGEND_ITEM_GAP };
}

/**
 * A legend at the top or the bottom. As in Excel, entries that do not fit on
 * one row wrap into a centred grid of equal columns, each as wide as the
 * widest entry; entries past the last row are left out.
 */
function draw_row_legend(
  context: DrawContext,
  entries: readonly LegendEntry[],
  side: "top" | "bottom",
  box: Box,
): Box {
  const available = box.right - box.left;
  const widths = entries.map((entry) => Math.min(legend_item_width(context, entry), available));
  const row = legend_row_height(context);
  const gaps = LEGEND_ITEM_GAP * (widths.length - 1);
  const one_row = widths.reduce((sum, width) => sum + width, 0) + gaps;
  const legend = context.svg.element(
    "g",
    { class: "sheetwrite-chart-legend", "data-placement": side },
    context.root,
  );

  let rows = 1;
  if (one_row <= available) {
    const top = side === "top" ? box.top : box.bottom - row;
    let x = box.left + (available - one_row) / 2;
    entries.forEach((entry, index) => {
      const width = widths[index] ?? 0;
      draw_legend_item(context, legend, entry, x, top + row / 2, width);
      x += width + LEGEND_ITEM_GAP;
    });
  } else {
    const widest = Math.max(...widths);
    const column = widest + LEGEND_ITEM_GAP;
    const columns = Math.max(1, Math.floor((available + LEGEND_ITEM_GAP) / column));
    rows = Math.min(MAX_LEGEND_ROWS, Math.ceil(entries.length / columns));
    const used = Math.min(columns, entries.length) * column - LEGEND_ITEM_GAP;
    const left = box.left + (available - used) / 2;
    const top = side === "top" ? box.top : box.bottom - rows * row;
    entries.slice(0, rows * columns).forEach((entry, index) => {
      const x = left + (index % columns) * column;
      const center_y = top + (Math.floor(index / columns) + 0.5) * row;
      draw_legend_item(context, legend, entry, x, center_y, widest);
    });
  }

  const height = rows * row;
  return side === "top"
    ? { ...box, top: box.top + height + AXIS_LABEL_GAP }
    : { ...box, bottom: box.bottom - height - AXIS_LABEL_GAP };
}

/**
 * Draws the legend and returns the box left for the plot. An overlaid legend
 * (Show the legend without overlapping the chart, cleared) takes no room.
 */
function draw_legend(context: DrawContext, box: Box): Box {
  const placement = context.view.chart.legend ?? CHART_AUTOMATIC_LEGEND;
  const entries = legend_entries(context.view);
  if (placement === "none" || entries.length === 0) return box;

  const rest =
    placement === "top" || placement === "bottom"
      ? draw_row_legend(context, entries, placement, box)
      : draw_side_legend(context, entries, placement, box);
  return context.view.chart.legendOverlay ? box : rest;
}

/** Draws the axis titles and returns the box that is left for tick labels and the plot. */
function draw_axis_titles(context: DrawContext, box: Box): Box {
  const axes = context.view.chart.axes;
  const region = { ...box };

  const style = context.text.axisTitle;
  if (axes?.xTitle) {
    context.svg.text(
      fit_text(axes.xTitle, region.right - region.left, style.size),
      {
        class: "sheetwrite-chart-axis-title",
        "data-axis": "x",
        x: (region.left + region.right) / 2,
        y: region.bottom - AXIS_LABEL_GAP,
        "text-anchor": "middle",
        ...style.attributes,
      },
      context.root,
    );
    region.bottom -= style.line;
  }

  if (axes?.yTitle) {
    const center_x = region.left + style.size;
    const center_y = (region.top + region.bottom) / 2;
    context.svg.text(
      fit_text(axes.yTitle, region.bottom - region.top, style.size),
      {
        class: "sheetwrite-chart-axis-title",
        "data-axis": "y",
        x: center_x,
        y: center_y,
        "text-anchor": "middle",
        transform: `rotate(-90 ${center_x} ${center_y})`,
        ...style.attributes,
      },
      context.root,
    );
    region.left += style.line;
  }

  // A combo chart's secondary axes have their titles at the right and over the plot.
  if (axes?.y2Title) {
    // Turned as the vertical title is, its baseline sits as far into its band.
    const center_x = region.right - style.line + style.size;
    const center_y = (region.top + region.bottom) / 2;
    context.svg.text(
      fit_text(axes.y2Title, region.bottom - region.top, style.size),
      {
        class: "sheetwrite-chart-axis-title",
        "data-axis": "y2",
        x: center_x,
        y: center_y,
        "text-anchor": "middle",
        transform: `rotate(-90 ${center_x} ${center_y})`,
        ...style.attributes,
      },
      context.root,
    );
    // The secondary labels end at the band, so a gap keeps them clear of the title, as in Excel.
    region.right -= style.line + AXIS_LABEL_GAP;
  }
  if (axes?.x2Title) {
    context.svg.text(
      fit_text(axes.x2Title, region.right - region.left, style.size),
      {
        class: "sheetwrite-chart-axis-title",
        "data-axis": "x2",
        x: (region.left + region.right) / 2,
        y: region.top + style.size,
        "text-anchor": "middle",
        ...style.attributes,
      },
      context.root,
    );
    region.top += style.line;
  }

  return region;
}

/** A grid line across `plot` at `pixel`; a `vertical` axis has horizontal grid lines. */
function grid_line(plot: Box, pixel: number, vertical: boolean): SvgAttributes {
  return vertical
    ? { x1: plot.left, x2: plot.right, y1: pixel, y2: pixel }
    : { x1: pixel, x2: pixel, y1: plot.top, y2: plot.bottom };
}

/** Minor gridlines: `MINOR_STEPS` steps between neighbouring ticks of `axis`. */
function draw_minor_gridlines(
  context: DrawContext,
  axis: Axis,
  plot: Box,
  vertical: boolean,
): void {
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-minor-gridlines", stroke: GRID_LINE_COLOR, "stroke-opacity": 0.5 },
    context.root,
  );
  const { ticks, step } = axis.scale;
  for (const tick of ticks.slice(0, -1)) {
    for (let minor = 1; minor < MINOR_STEPS; minor += 1) {
      const pixel = axis_pixel(axis, tick + (step * minor) / MINOR_STEPS);
      context.svg.element("line", grid_line(plot, pixel, vertical), group);
    }
  }
}

/**
 * Value labels plus a grid line at each tick; `vertical` axes run from bottom
 * to top. Each label takes `label_extent` pixels along the axis; on an axis
 * too short for all of them, every n-th label is drawn, as on category axes.
 * `format` can leave out the major gridlines and add minor ones. The labels
 * are in `style`, the value axis's font unless given.
 */
function draw_value_axis(
  context: DrawContext,
  axis: Axis,
  plot: Box,
  vertical: boolean,
  labels: readonly string[],
  label_extent: number,
  format?: { readonly majorGridlines?: boolean; readonly minorGridlines?: boolean },
  far = false,
  style = context.text.value,
): void {
  if (format?.minorGridlines) draw_minor_gridlines(context, axis, plot, vertical);
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-value-axis", ...style.attributes },
    context.root,
  );
  const stride = label_stride(axis, label_extent);
  const gridlines = format?.majorGridlines !== false;

  axis.scale.ticks.forEach((tick, index) => {
    const pixel = axis_pixel(axis, tick);
    if (gridlines) {
      context.svg.element(
        "line",
        { ...grid_line(plot, pixel, vertical), stroke: GRID_LINE_COLOR },
        group,
      );
    }
    if (index % stride !== 0) return;

    const label = labels[index] ?? "";
    // A deleted axis has no labels.
    if (label === "") return;
    context.svg.text(label, value_label_position(plot, pixel, vertical, far, style.size), group);
  });
}

/**
 * Where a value axis label at `pixel` sits: left of a vertical axis and under
 * a horizontal one, or right of it and over it when the axis crosses at the
 * far end (`far`), as with Categories in reverse order.
 */
function value_label_position(
  plot: Box,
  pixel: number,
  vertical: boolean,
  far: boolean,
  font_size: number,
): Record<string, string | number> {
  if (vertical) {
    return {
      x: far ? plot.right + AXIS_LABEL_GAP : plot.left - AXIS_LABEL_GAP,
      y: pixel,
      "text-anchor": far ? "start" : "end",
      "dominant-baseline": "central",
    };
  }
  const y = far ? plot.top - AXIS_LABEL_GAP : plot.bottom + AXIS_LABEL_GAP + font_size;
  return { x: pixel, y, "text-anchor": "middle" };
}

/** `tiers` with the categories in reverse order, for an axis that runs from its far end. */
function reversed_tiers(tiers: CategoryTiers, count: number): CategoryTiers {
  return {
    inner: tiers.inner.toReversed(),
    outer: tiers.outer.map((groups) =>
      groups
        .map((group) => ({
          start: count - group.end,
          end: count - group.start,
          label: group.label,
        }))
        .toReversed(),
    ),
    depths: tiers.depths.toReversed(),
  };
}

/**
 * Category labels on one axis. When labels would overlap, only every n-th label
 * is drawn, so the visible labels keep their full text where they fit.
 * `label_width` is the room left of a vertical axis; horizontal labels fit their band.
 */
function draw_category_labels(
  context: DrawContext,
  labels: readonly string[],
  plot: Box,
  vertical: boolean,
  label_width: number,
  placement: CategoryLabelPlacement = {},
): void {
  if (labels.length === 0) return;
  // Excel puts the labels next to the category axis line, which sits at zero.
  const axis_line = placement.axisLine ?? (vertical ? plot.left : plot.bottom);
  const tick_step =
    (vertical ? plot.bottom - plot.top : plot.right - plot.left) / Math.max(1, labels.length - 1);

  const style = context.text.category;
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-category-axis", ...style.attributes },
    context.root,
  );
  const length = vertical ? plot.bottom - plot.top : plot.right - plot.left;
  const band = length / labels.length;
  const label_extent = vertical
    ? style.line
    : Math.max(...labels.map((label) => text_width(label, style.size))) + AXIS_LABEL_GAP;
  const fit_stride = Math.max(1, Math.ceil(label_extent / band));
  // A horizontal label wider than its band is clamped inside the plot (see
  // below), so the first label moves right by up to half the difference. The
  // stride leaves room for that move, so the labels keep one spacing along
  // the axis.
  const widest = label_extent - AXIS_LABEL_GAP;
  const stride =
    vertical || widest <= band
      ? fit_stride
      : Math.max(fit_stride, Math.ceil((1.5 * widest + AXIS_LABEL_GAP) / band - 0.5));

  // The right edge of the last horizontal label drawn.
  let drawn_right = Number.NEGATIVE_INFINITY;
  for (let index = 0; index < labels.length; index += stride) {
    const label = labels[index] ?? "";
    const center = placement.onTicks ? index * tick_step : (index + 0.5) * band;
    if (vertical) {
      context.svg.text(
        fit_text(label, label_width, style.size),
        {
          x: placement.far ? axis_line + AXIS_LABEL_GAP : axis_line - AXIS_LABEL_GAP,
          y: plot.top + center,
          "text-anchor": placement.far ? "start" : "end",
          "dominant-baseline": "central",
        },
        group,
      );
    } else {
      const text = fit_text(label, band * stride - AXIS_LABEL_GAP, style.size);
      // A label wider than its band is clamped inside the plot's left and
      // right edges. Past the left edge, the first label would run into the
      // lowest label of the value axis. A label that would still reach the
      // label drawn before it is left out.
      const half = text_width(text, style.size) / 2;
      const x = Math.min(Math.max(plot.left + center, plot.left + half), plot.right - half);
      if (x - half < drawn_right + AXIS_LABEL_GAP) continue;
      drawn_right = x + half;
      context.svg.text(
        text,
        {
          x,
          y: placement.far ? axis_line - AXIS_LABEL_GAP : axis_line + AXIS_LABEL_GAP + style.size,
          "text-anchor": "middle",
        },
        group,
      );
    }
  }
}

/** Where category labels go: on the tick marks instead of between them, and along which axis line. */
interface CategoryLabelPlacement {
  /** Axis position › On tick marks: each label sits on its tick, the first and last at the plot's ends. */
  readonly onTicks?: boolean;
  /** The pixel of the category axis line across the value axis; the plot's edge without it. */
  readonly axisLine?: number;
  /** Label Position › High: the labels sit right of `axisLine`, or over it, instead of left or under. */
  readonly far?: boolean;
}

/**
 * The pixel category labels follow across the value axis: Label Position ›
 * Low and High put them at the plot's `low` and `high` edges, and Next to
 * Axis at the axis line, which crosses at `zero`.
 */
function category_label_line(
  position: ChartAxis["labelPosition"],
  zero: number,
  low: number,
  high: number,
): number {
  if (position === "low") return low;
  if (position === "high") return high;
  return Math.min(Math.max(zero, Math.min(low, high)), Math.max(low, high));
}

/** Pixels between a data table cell's text and its borders. */
const TABLE_CELL_PADDING = 3;
/** The share of the chart's width the series names of a data table may take. */
const TABLE_NAMES_MAX_SHARE = 0.3;
/** The kinds Excel draws a data table for. */
const TABLE_KINDS: ReadonlySet<ChartKind> = new Set(["column", "bar", "line", "area"]);

/** A data table measured for its chart: Chart Elements › Data Table. */
interface DataTable {
  /** The width of the column of series names left of the plot area. */
  names_width: number;
  /** The height of the category row and the series rows. */
  height: number;
  /** The height of one row: a line of text and its padding. */
  row_height: number;
  /** The series of each row, top down: a bar chart lists them bottom up, as its bars stack. */
  order: number[];
  legend_keys: boolean;
}

/** The chart's data table, measured for a chart `width` wide; null when it shows none. */
function data_table(context: DrawContext, width: number): DataTable | null {
  const { view } = context;
  const table = view.chart.dataTable;
  if (table === undefined || !TABLE_KINDS.has(view.chart.kind) || view.series.length === 0) {
    return null;
  }

  const style = context.text.table;
  const legend_keys = table.legendKeys === true;
  const key_width = legend_keys ? LEGEND_SWATCH_SIZE + LEGEND_SWATCH_GAP : 0;
  const widest = Math.max(...view.series.map((entry) => text_width(entry.name, style.size)));
  const row_height = style.line + 2 * TABLE_CELL_PADDING;
  const order = view.series.map((_, index) => index);
  if (view.chart.kind === "bar" && view.chart.axes?.y?.reverse !== true) order.reverse();
  return {
    names_width: Math.min(
      // Rounded up, so the widest name fits whatever the float error.
      Math.ceil(widest + key_width + 2 * TABLE_CELL_PADDING),
      width * TABLE_NAMES_MAX_SHARE,
    ),
    height: (view.series.length + 1) * row_height,
    row_height,
    order,
    legend_keys,
  };
}

/**
 * Draw `table` from `top` down, as Excel 16.0.20625 draws a data table: the
 * category row over the plot area's width, one column per category, then a
 * row per series that starts with its name, and its key, left of the plot
 * area. The corner left of the category row stays empty and unbordered.
 */
function draw_data_table(
  context: DrawContext,
  table: DataTable,
  plot: Box,
  top: number,
  labels: readonly string[],
  flip = false,
): void {
  const { chart, series } = context.view;
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-data-table", ...context.text.table.attributes },
    context.root,
  );
  const band = (plot.right - plot.left) / Math.max(1, labels.length);
  const left = plot.left - table.names_width;
  const bottom = top + table.height;
  // A cell too narrow for even an ellipsis stays empty.
  const cell = (text: string, column: number, row: number): void => {
    const fitted = fit_text(text, band - 2 * TABLE_CELL_PADDING, context.text.table.size);
    if (fitted === "") return;
    context.svg.text(
      fitted,
      {
        x: plot.left + ((flip ? labels.length - 1 - column : column) + 0.5) * band,
        y: top + (row + 0.5) * table.row_height,
        "text-anchor": "middle",
        "dominant-baseline": "central",
      },
      group,
    );
  };

  labels.forEach((label, column) => cell(label, column, 0));
  table.order.forEach((series_index, position) => {
    const entry = series[series_index];
    if (entry === undefined) return;
    const row = position + 1;
    const center = top + (row + 0.5) * table.row_height;
    let x = left + TABLE_CELL_PADDING;
    if (table.legend_keys) {
      context.svg.element(
        "rect",
        {
          x,
          y: center - LEGEND_SWATCH_SIZE / 2,
          width: LEGEND_SWATCH_SIZE,
          height: LEGEND_SWATCH_SIZE,
          fill: swatch_color(chart, series_index),
        },
        group,
      );
      x += LEGEND_SWATCH_SIZE + LEGEND_SWATCH_GAP;
    }
    context.svg.text(
      fit_text(entry.name, plot.left - TABLE_CELL_PADDING - x, context.text.table.size),
      { x, y: center, "dominant-baseline": "central" },
      group,
    );
    labels.forEach((_, column) => {
      const value = entry.values[column];
      if (value === null || value === undefined) return;
      const format = entry.numberFormats[column] ?? null;
      cell(format_value(value, format, entry.numberLocale), column, row);
    });
  });

  // Excel 16.0.20625's parts: the outline goes around the values, around
  // the series names, and under the category row; Horizontal and Vertical
  // are the lines inside, between the series rows and the categories.
  const format = chart.dataTable;
  const header_bottom = top + table.row_height;
  const path: string[] = [];
  if (format?.outline !== false) {
    path.push(
      `M${plot.left} ${top}H${plot.right}V${bottom}H${left}V${header_bottom}H${plot.right}`,
      `M${plot.left} ${top}V${bottom}`,
    );
  }
  if (format?.horizontalBorders !== false) {
    for (let row = 2; row <= table.order.length; row += 1) {
      path.push(`M${left} ${top + row * table.row_height}H${plot.right}`);
    }
  }
  if (format?.verticalBorders !== false) {
    for (let column = 1; column < labels.length; column += 1) {
      path.push(`M${plot.left + column * band} ${top}V${bottom}`);
    }
  }
  if (path.length > 0) {
    context.svg.element(
      "path",
      {
        d: path.join(""),
        fill: "none",
        stroke: GRID_LINE_COLOR,
        class: "sheetwrite-chart-data-table-borders",
      },
      group,
    );
  }
}

/** One group of an outer category level: the categories `start` to `end - 1`. */
interface CategoryGroup {
  start: number;
  end: number;
  label: string;
}

/**
 * Multi-level category labels. Rows run from the axis outward: the inner
 * labels first, then each outer level from the innermost to the outermost.
 */
interface CategoryTiers {
  /** The label of each category. */
  inner: string[];
  /** The groups of each outer level, from the axis outward. */
  outer: CategoryGroup[][];
  /** For each boundary between categories, 0 to the count, the label rows its divider crosses. */
  depths: Int32Array;
}

/**
 * The tiers of the first `count` categories of `source`, grouped as Excel
 * groups multi-level labels: a group starts at a label on its level or where
 * a group of an outer level starts, and a blank label continues it.
 */
function category_tiers(source: ChartSeriesView, count: number): CategoryTiers {
  const locale = source.numberLocale;
  const inner: string[] = [];
  for (let index = 0; index < count; index += 1) {
    inner.push(
      category_text(source.categories[index], source.categoryFormats[index] ?? null, locale),
    );
  }

  const starts = new Uint8Array(count + 1);
  starts[0] = 1;
  starts[count] = 1;
  const depths = new Int32Array(count + 1).fill(1);
  const outer: CategoryGroup[][] = [];

  // From the outermost level in, so each level knows where the outer groups start.
  for (const level of source.categoryLevels) {
    for (let index = 0; index < count; index += 1) {
      if ((level.labels[index] ?? null) !== null) starts[index] = 1;
    }

    const groups: CategoryGroup[] = [];
    let start = 0;
    for (let index = 1; index <= count; index += 1) {
      if (starts[index] === 0) continue;
      const label = category_text(level.labels[start], level.formats[start] ?? null, locale);
      groups.push({ start, end: index, label });
      start = index;
    }

    for (let index = 0; index <= count; index += 1) {
      depths[index] = (depths[index] ?? 1) + (starts[index] ?? 0);
    }
    outer.unshift(groups);
  }

  return { inner, outer, depths };
}

/**
 * `text` wrapped at spaces onto lines of at most `max_width`, as Excel wraps
 * the labels of outer category levels. The last line ends with an ellipsis
 * when text is left over.
 */
function wrap_text(text: string, max_width: number, font_size: number): string[] {
  const characters = Math.floor(max_width / (font_size * GLYPH_WIDTH_RATIO));
  const lines: string[] = [];
  let rest = text;

  while (lines.length < MAX_GROUP_LABEL_LINES - 1 && rest.length > characters) {
    const space = rest.lastIndexOf(" ", characters);
    if (space <= 0) break;
    lines.push(rest.slice(0, space));
    rest = rest.slice(space + 1);
  }

  lines.push(fit_text(rest, max_width, font_size));
  return lines;
}

/** How the rows of multi-level category labels are drawn. */
interface TierLayout {
  /** The inner labels turn to read upward, as Excel turns labels that do not fit their band. */
  rotated: boolean;
  /** Every `stride`-th inner label is drawn, so drawn labels do not overlap. */
  stride: number;
  /** The extent of each row across the axis, from the axis outward. */
  sizes: number[];
  /** The text lines of each outer group, by row. */
  lines: string[][][];
}

/**
 * The layout of `tiers` over category bands of `band` pixels. On a vertical
 * axis the inner labels take `inner_size` and each outer label reads upward,
 * because Excel has no horizontal outer labels in bar charts. On a horizontal
 * axis inner labels that do not fit turn upward and take at most
 * `inner_size`, and outer labels wrap within their group. Labels are drawn
 * in `style`.
 */
function tier_layout(
  tiers: CategoryTiers,
  band: number,
  vertical: boolean,
  inner_size: number,
  style: TextStyle,
): TierLayout {
  const widest = Math.max(0, ...tiers.inner.map((label) => text_width(label, style.size)));
  const rotated = !vertical && widest + AXIS_LABEL_GAP > band;
  const stride = vertical || rotated ? Math.max(1, Math.ceil(style.line / band)) : 1;
  const sizes = [vertical ? inner_size : rotated ? Math.min(widest, inner_size) : style.line];

  const lines = tiers.outer.map((groups) => {
    const row = groups.map((group) => {
      const span = (group.end - group.start) * band - AXIS_LABEL_GAP;
      return vertical
        ? [fit_text(group.label, span, style.size)]
        : wrap_text(group.label, span, style.size);
    });
    sizes.push(Math.max(1, ...row.map((group_lines) => group_lines.length)) * style.line);
    return row;
  });

  return { rotated, stride, sizes, lines };
}

/** The distance from the axis to the far edge of all label rows. */
function tier_extent(layout: TierLayout): number {
  return layout.sizes.reduce((total, size) => total + AXIS_LABEL_GAP + size, 0);
}

/**
 * Multi-level category labels with dividers, as Excel draws them: a row of
 * labels per level, each outer label once and centered on its group. A
 * divider between two categories crosses the inner row and every outer row
 * where a group ends there.
 */
function draw_category_tiers(
  context: DrawContext,
  tiers: CategoryTiers,
  layout: TierLayout,
  plot: Box,
  vertical: boolean,
): void {
  const count = tiers.inner.length;
  const start = vertical ? plot.top : plot.left;
  const band = ((vertical ? plot.bottom : plot.right) - start) / count;
  const edges: number[] = [];
  let edge = 0;
  for (const size of layout.sizes) {
    edge += AXIS_LABEL_GAP + size;
    edges.push(edge);
  }

  // With skipped inner labels, only the dividers between groups are drawn.
  const dividers = context.svg.element(
    "g",
    { class: "sheetwrite-chart-category-dividers", stroke: GRID_LINE_COLOR },
    context.root,
  );
  for (let index = 0; index <= count; index += 1) {
    const depth = tiers.depths[index] ?? 1;
    if (depth === 1 && layout.stride > 1) continue;

    const along = start + index * band;
    const across = edges[depth - 1] ?? edge;
    const ends = vertical
      ? { x1: plot.left, x2: plot.left - across, y1: along, y2: along }
      : { x1: along, x2: along, y1: plot.bottom, y2: plot.bottom + across };
    context.svg.element("line", ends, dividers);
  }

  const style = context.text.category;
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-category-axis", ...style.attributes },
    context.root,
  );
  const inner_size = layout.sizes[0] ?? 0;
  for (let index = 0; index < count; index += layout.stride) {
    const label = tiers.inner[index] ?? "";
    const center = start + (index + 0.5) * band;
    const y = plot.bottom + AXIS_LABEL_GAP;
    const attributes: Record<string, string | number> = vertical
      ? {
          x: plot.left - AXIS_LABEL_GAP,
          y: center,
          "text-anchor": "end",
          "dominant-baseline": "central",
        }
      : layout.rotated
        ? {
            x: center,
            y,
            "text-anchor": "end",
            "dominant-baseline": "central",
            transform: `rotate(-90 ${center} ${y})`,
          }
        : { x: center, y: y + style.size, "text-anchor": "middle" };
    const fitted = fit_text(
      label,
      vertical || layout.rotated ? inner_size : band - AXIS_LABEL_GAP,
      style.size,
    );
    context.svg.text(fitted, { ...attributes, "data-level": 0 }, group);
  }

  layout.lines.forEach((row, row_index) => {
    const near = (edges[row_index] ?? 0) + AXIS_LABEL_GAP;
    const groups = tiers.outer[row_index] ?? [];

    groups.forEach((entry, group_index) => {
      const center = start + ((entry.start + entry.end) / 2) * band;
      (row[group_index] ?? []).forEach((line, line_index) => {
        if (line === "") return;

        const x = plot.left - near - style.line / 2;
        const attributes: Record<string, string | number> = vertical
          ? {
              x,
              y: center,
              "text-anchor": "middle",
              "dominant-baseline": "central",
              transform: `rotate(-90 ${x} ${center})`,
            }
          : {
              x: center,
              y: plot.bottom + near + style.size + line_index * style.line,
              "text-anchor": "middle",
            };
        context.svg.text(line, { ...attributes, "data-level": row_index + 1 }, group);
      });
    });
  });
}

/** The pixel of value zero, or of the nearest axis end when zero is outside the axis. */
function baseline_pixel(axis: Axis): number {
  const zero = Math.min(Math.max(0, axis.scale.min), axis.scale.max);
  return axis_pixel(axis, zero);
}

/** Where one data label goes: its point, the text, and how the text sits on the point. */
interface LabelPlacement {
  index: number;
  x: number;
  y: number;
  anchor: "start" | "middle" | "end";
}

/** The data labels of series `series_index`, one text per placement. */
function draw_data_labels(
  context: DrawContext,
  series_index: number,
  placements: readonly LabelPlacement[],
  categories: readonly string[],
): void {
  const { chart } = context.view;
  const labels = seriesLabels(chart, series_index);
  const series = context.view.series[series_index];
  if (!labels || !series || placements.length === 0) return;
  // Excel draws data labels in the chart's text color, with no outline, even over a bar.
  const style = text_style(TEXT_POINTS, labels.text, chart.dataLabels?.text, chart.text);
  const group = context.svg.element(
    "g",
    {
      class: "sheetwrite-chart-data-labels",
      "dominant-baseline": "central",
      ...style.attributes,
    },
    context.root,
  );
  for (const { index, x, y, anchor } of placements) {
    const text = labelText(labels, series, index, categories[index] ?? "", null);
    if (text !== "") context.svg.text(text, { x, y, "text-anchor": anchor }, group);
  }
}

/**
 * Where a bar's label goes at its Label Position: `end` and `base` are the
 * pixels of the bar's value and of its baseline along the value axis, and
 * `across` the pixel of its middle across it. Outside End is the default.
 */
function bar_label(
  index: number,
  end: number,
  base: number,
  across: number,
  horizontal: boolean,
  position: string | undefined,
  font_size: number,
): LabelPlacement {
  // The direction the bar grows in, in pixels.
  const grows = end >= base ? 1 : -1;
  const offset = horizontal ? LABEL_OFFSET : LABEL_OFFSET + font_size / 2;
  const along =
    position === "center"
      ? (end + base) / 2
      : position === "insideEnd"
        ? end - grows * offset
        : position === "insideBase"
          ? base + grows * offset
          : end + grows * offset;
  if (!horizontal) return { index, x: across, y: along, anchor: "middle" };
  const toward_end = position === "insideEnd" ? -grows : grows;
  const anchor = position === "center" ? "middle" : toward_end > 0 ? "start" : "end";
  return { index, x: along, y: across, anchor };
}

/** Where the label of a line, area or scatter point goes; Right is the default of lines. */
function point_label(
  index: number,
  x: number,
  y: number,
  position: string | undefined,
  automatic: string,
  font_size: number,
): LabelPlacement {
  switch (position ?? automatic) {
    case "left":
      return { index, x: x - LABEL_OFFSET, y, anchor: "end" };
    case "right":
      return { index, x: x + LABEL_OFFSET, y, anchor: "start" };
    case "above":
      return { index, x, y: y - LABEL_OFFSET - font_size / 2, anchor: "middle" };
    case "below":
      return { index, x, y: y + LABEL_OFFSET + font_size / 2, anchor: "middle" };
    default:
      return { index, x, y, anchor: "middle" };
  }
}

/**
 * One rect per bar; with more categories than pixels along the category
 * axis, each series draws its bars as the subpaths of one path instead, with
 * the same geometry. A 10,000-point series then adds one element, not 10,000.
 */
function draw_bars(
  context: DrawContext,
  axis: Axis,
  plot: Box,
  horizontal: boolean,
  categories: readonly string[],
  flip: boolean,
  { stacks, members }: DrawnPlot,
  slots?: Pick<DateSlots, "positions" | "count">,
): void {
  const { series, chart } = context.view;
  const points = point_count(series);
  if (points === 0 || members.length === 0) return;
  // A date axis has a slot per day (month, year); its bars sit in their dates' slots.
  const count = slots?.count ?? points;

  const length = horizontal ? plot.bottom - plot.top : plot.right - plot.left;
  const is_dense = count > length;
  const band = length / count;
  // Excel's layout: a band holds the bars, overlapping by the overlap share of
  // one bar's width, and the gap width share of one bar's width between groups.
  // A stacked chart's bars sit on each other, at its own gap width.
  const overlap =
    (chart.overlap ?? (stacks ? CHART_AUTOMATIC_STACKED_OVERLAP : CHART_AUTOMATIC_OVERLAP)) / 100;
  const gap =
    (chart.gapWidth ?? (stacks ? CHART_AUTOMATIC_STACKED_GAP_WIDTH : CHART_AUTOMATIC_GAP_WIDTH)) /
    100;
  const bar_size = band / (members.length - (members.length - 1) * overlap + gap);
  const bar_step = bar_size * (1 - overlap);
  const group_offset = (bar_size * gap) / 2;
  const zero = baseline_pixel(axis);

  // `members` are the series these bars draw: every series, or a combo chart's
  // columns on one axis, which take the band's slots among themselves.
  members.forEach((series_index, member) => {
    const entry = series[series_index];
    if (entry === undefined) return;
    const format = chart.series[series_index];
    const group = context.svg.element(
      "g",
      {
        class: "sheetwrite-chart-series",
        fill:
          format?.fill === undefined
            ? seriesColor(chart, series_index)
            : chartCssColor(format.fill),
        ...strokeAttributes(format?.line, null),
      },
      context.root,
    );
    const labels = seriesLabels(chart, series_index);
    const placements: LabelPlacement[] = [];
    let path = "";

    entry.values.forEach((value, index) => {
      const top = stacks ? (stacks.tops[member]?.[index] ?? null) : value;
      if (top === null) return;

      const value_pixel = axis_pixel(axis, top);
      const bottom = stacks?.bases[member]?.[index];
      const baseline = bottom === undefined || bottom === null ? zero : axis_pixel(axis, bottom);
      // `flip` runs the categories, and the bars in each, from the far end of the axis.
      const slot_index = slots?.positions[index] ?? index;
      const position = flip ? count - 1 - slot_index : slot_index;
      const slot = flip ? members.length - 1 - member : member;
      const along = position * band + group_offset + slot * bar_step;
      const low = Math.min(value_pixel, baseline);
      const extent = Math.abs(value_pixel - baseline);
      const rect = horizontal
        ? { x: low, y: plot.top + along, width: extent, height: bar_size }
        : { x: plot.left + along, y: low, width: bar_size, height: extent };
      if (is_dense) {
        path += `M${rect.x} ${rect.y}h${rect.width}v${rect.height}h${-rect.width}Z`;
        return;
      }
      context.svg.element("rect", { class: "sheetwrite-chart-bar", ...rect }, group);
      if (showsLabels(labels)) {
        const across = (horizontal ? plot.top : plot.left) + along + bar_size / 2;
        placements.push(
          bar_label(
            index,
            value_pixel,
            baseline,
            across,
            horizontal,
            // Excel centers a stacked bar's labels in the bar.
            labels?.position ?? (stacks ? "center" : undefined),
            context.text.labels.size,
          ),
        );
      }
    });
    if (path !== "") {
      context.svg.element("path", { class: "sheetwrite-chart-bars", d: path }, group);
    }
    draw_data_labels(context, series_index, placements, categories);
  });
}

interface PlottedSeries {
  /** Horizontal pixel of each point; `NaN` when the point has no x. */
  xs: number[];
  values: ReadonlyArray<number | null>;
  /** A stacked area's lower edge: the value each point sits on. */
  bases?: ReadonlyArray<number | null>;
}

/** Indices to draw: every point when the series fits the plot width, the per-pixel extremes otherwise. */
function drawn_indices(points: PlottedSeries, plot_width: number): number[] {
  if (points.values.length <= plot_width) return points.values.map((_, index) => index);
  return thinToPixels(points.xs, points.values);
}

/** Runs of consecutive drawable points; a `null` value or a missing x ends a run. */
function point_runs(
  points: PlottedSeries,
  indices: readonly number[],
  axis: Axis,
): Array<Array<[number, number]>> {
  const runs: Array<Array<[number, number]>> = [];
  let current: Array<[number, number]> = [];

  for (const index of indices) {
    const value = points.values[index] ?? null;
    const x = points.xs[index] ?? Number.NaN;
    if (value === null || !Number.isFinite(x)) {
      if (current.length > 0) runs.push(current);
      current = [];
      continue;
    }
    current.push([x, axis_pixel(axis, value)]);
  }
  if (current.length > 0) runs.push(current);

  return runs;
}

function path_data(run: ReadonlyArray<readonly [number, number]>): string {
  return run.map(([x, y], index) => `${index === 0 ? "M" : "L"}${x} ${y}`).join("");
}

/**
 * The markers of one series at `points`, as one path: filled with the
 * marker's Fill and outlined with its Border, both the series color at 0.75
 * pt when Automatic, as Excel draws them. An X, star or plus is all border.
 */
function draw_markers(
  context: DrawContext,
  group: Element,
  marker: Readonly<ChartMarker>,
  color: string,
  points: ReadonlyArray<readonly [number, number]>,
  class_name = "sheetwrite-chart-markers",
): void {
  const symbol = marker.symbol ?? "circle";
  if (symbol === "none" || points.length === 0) return;
  const size = (marker.size ?? CHART_AUTOMATIC_MARKER_POINTS) * POINTS_TO_PIXELS;
  let d = "";
  for (const [x, y] of points) d += markerPath(symbol, x, y, size);
  const border = strokeAttributes(
    marker.line,
    color,
    CHART_AUTOMATIC_MARKER_BORDER_POINTS * POINTS_TO_PIXELS,
  );
  const fill = marker.fill === undefined ? color : chartCssColor(marker.fill);
  context.svg.element(
    "path",
    {
      class: class_name,
      d,
      fill: isStrokedSymbol(symbol) ? "none" : fill,
      ...border,
    },
    group,
  );
}

/** One cubic segment of a smoothed line: its start, two control points and end. */
type CurveSegment = readonly [number, number, number, number, number, number, number, number];

/**
 * The cubic segments of a smoothed line through `run`. Each control point
 * sits a sixth of the neighbouring points' chord from its point (a
 * Catmull-Rom spline), which matches Excel 16.0.20625's pictures.
 */
function curve_segments(run: ReadonlyArray<readonly [number, number]>): CurveSegment[] {
  const segments: CurveSegment[] = [];
  for (let index = 0; index < run.length - 1; index += 1) {
    const [x0, y0] = run[Math.max(0, index - 1)] ?? [0, 0];
    const [x1, y1] = run[index] ?? [0, 0];
    const [x2, y2] = run[index + 1] ?? [0, 0];
    const [x3, y3] = run[Math.min(run.length - 1, index + 2)] ?? [0, 0];
    segments.push([
      x1,
      y1,
      x1 + (x2 - x0) / SMOOTH_SHARE,
      y1 + (y2 - y0) / SMOOTH_SHARE,
      x2 - (x3 - x1) / SMOOTH_SHARE,
      y2 - (y3 - y1) / SMOOTH_SHARE,
      x2,
      y2,
    ]);
  }
  return segments;
}

/** The SVG path of a line through `run`, in curves when `smooth`. */
function line_path(run: ReadonlyArray<readonly [number, number]>, smooth: boolean): string {
  const first = run[0];
  if (!smooth || run.length < 3 || !first) return path_data(run);
  let d = `M${first[0]} ${first[1]}`;
  for (const [, , c1x, c1y, c2x, c2y, x2, y2] of curve_segments(run)) {
    d += `C${c1x} ${c1y} ${c2x} ${c2y} ${x2} ${y2}`;
  }
  return d;
}

/** `run` shifted `distance` pixels to its left, each point along the average normal of its segments. */
function offset_run(
  run: ReadonlyArray<readonly [number, number]>,
  distance: number,
): Array<[number, number]> {
  return run.map(([x, y], index) => {
    const [px, py] = run[Math.max(0, index - 1)] ?? [x, y];
    const [nx, ny] = run[Math.min(run.length - 1, index + 1)] ?? [x, y];
    const dx = nx - px;
    const dy = ny - py;
    const length = Math.hypot(dx, dy) || 1;
    return [x + (dy / length) * distance, y - (dx / length) * distance];
  });
}

/**
 * Draws the line of a line or scatter series through `run`: its stroke, cap
 * and join (round, as Excel's lines are, when Automatic), smoothed when the
 * series is, and split into the strokes of its Compound type.
 */
function draw_series_line(
  context: DrawContext,
  group: Element,
  run: ReadonlyArray<readonly [number, number]>,
  series: Readonly<ChartSeries> | undefined,
  color: string,
  class_name = "sheetwrite-chart-line",
): void {
  const line = series?.line;
  const stroke = strokeAttributes(line, color, LINE_WIDTH);
  if (stroke.stroke === "none" || run.length < 2) return;
  const smooth = series?.smooth === true;
  const width = Number(stroke["stroke-width"] ?? LINE_WIDTH);
  const attributes = {
    class: class_name,
    fill: "none",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    ...stroke,
  };
  const compound = line?.compound ?? "single";
  if (compound === "single") {
    context.svg.element("path", { ...attributes, d: line_path(run, smooth) }, group);
    return;
  }
  // Each stroke follows the line at its offset; a smoothed line is offset along its curve.
  const points = smooth ? flatten_curve(run) : run;
  for (const part of COMPOUND_STROKES[compound] ?? []) {
    context.svg.element(
      "path",
      {
        ...attributes,
        d: path_data(offset_run(points, part.offset * width)),
        "stroke-width": part.width * width,
      },
      group,
    );
  }
}

/** The smoothed line through `run` as a polyline of `CURVE_STEPS` points per segment. */
function flatten_curve(run: ReadonlyArray<readonly [number, number]>): Array<[number, number]> {
  const points: Array<[number, number]> = [];
  for (const [x1, y1, c1x, c1y, c2x, c2y, x2, y2] of curve_segments(run)) {
    for (let step = 0; step < CURVE_STEPS; step += 1) {
      const t = step / CURVE_STEPS;
      const u = 1 - t;
      points.push([
        u * u * u * x1 + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * x2,
        u * u * u * y1 + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * y2,
      ]);
    }
  }
  const last = run[run.length - 1];
  if (last) points.push([last[0], last[1]]);
  return points;
}
/**
 * The label placements of the drawn points of one series. A series with more
 * points than pixels across the plot has no labels: they could not be read.
 */
function point_labels(
  context: DrawContext,
  series_index: number,
  points: PlottedSeries,
  indices: readonly number[],
  axis: Axis,
  plot_width: number,
): LabelPlacement[] {
  const labels = seriesLabels(context.view.chart, series_index);
  if (!showsLabels(labels) || points.values.length > plot_width) return [];
  const area = chartSeriesKind(context.view.chart, series_index) === "area";
  const automatic = area ? "center" : "right";
  const zero = baseline_pixel(axis);
  const placements: LabelPlacement[] = [];
  for (const index of indices) {
    const value = points.values[index] ?? null;
    const x = points.xs[index] ?? Number.NaN;
    if (value === null || !Number.isFinite(x)) continue;
    // Excel centers an area's label between the point and the area's lower edge.
    const base = points.bases?.[index];
    const y = axis_pixel(axis, value);
    const center = area
      ? (y + (base === undefined || base === null ? zero : axis_pixel(axis, base))) / 2
      : y;
    placements.push(
      point_label(
        index,
        x,
        (labels?.position ?? automatic) === "center" ? center : y,
        labels?.position,
        automatic,
        context.text.labels.size,
      ),
    );
  }
  return placements;
}

function draw_lines(
  context: DrawContext,
  axis: Axis,
  plot: Box,
  plotted: readonly (PlottedSeries & { readonly index: number })[],
  filled: boolean,
  categories: readonly string[],
): void {
  const { chart } = context.view;
  const baseline = baseline_pixel(axis);
  const width = plot.right - plot.left;

  plotted.forEach((points) => {
    const series_index = points.index;
    const format = chart.series[series_index];
    const color = seriesColor(chart, series_index);
    const group = context.svg.element("g", { class: "sheetwrite-chart-series" }, context.root);
    const indices = drawn_indices(points, width);
    const runs = point_runs(points, indices, axis);
    // A stacked area's runs close along the top of the areas under it; an area has no gaps.
    const base_runs = points.bases
      ? point_runs({ xs: points.xs, values: points.bases }, indices, axis)
      : null;
    const stroke = strokeAttributes(format?.line, color, filled ? undefined : LINE_WIDTH);

    runs.forEach((run, run_index) => {
      const first = run[0];
      const last = run[run.length - 1];
      if (!first || !last) return;

      if (filled) {
        // The automatic fill is translucent so gridlines show through; a chosen fill is opaque.
        context.svg.element(
          "path",
          {
            class: "sheetwrite-chart-area",
            d: `${path_data(run)}${
              base_runs
                ? (base_runs[run_index] ?? [])
                    .toReversed()
                    .map(([x, y]) => `L${x} ${y}`)
                    .join("")
                : `L${last[0]} ${baseline}L${first[0]} ${baseline}`
            }Z`,
            // Excel fills areas opaquely, so a later area hides an earlier one.
            fill: format?.fill === undefined ? color : chartCssColor(format.fill),
            ...stroke,
          },
          group,
        );
      } else if (run.length > 1) {
        draw_series_line(context, group, run, format, color);
      } else if (format?.marker === undefined) {
        // A point between two gaps has no segment, so it gets a marker to stay visible.
        context.svg.element(
          "circle",
          {
            class: "sheetwrite-chart-point",
            cx: first[0],
            cy: first[1],
            r: POINT_RADIUS,
            fill: color,
          },
          group,
        );
      }
    });
    if (!filled && format?.marker !== undefined) {
      draw_markers(context, group, format.marker, swatch_color(chart, series_index), runs.flat());
    }
    const placements = point_labels(context, series_index, points, indices, axis, width);
    draw_data_labels(context, series_index, placements, categories);
  });
}

/** Scatter series: their markers, and a line through them when the series has one. */
function draw_points(
  context: DrawContext,
  axis: Axis,
  plot: Box,
  plotted: readonly PlottedSeries[],
  categories: readonly string[],
): void {
  const { chart } = context.view;
  const width = plot.right - plot.left;
  plotted.forEach((points, series_index) => {
    const format = chart.series[series_index];
    const color = swatch_color(chart, series_index);
    const group = context.svg.element(
      "g",
      { class: "sheetwrite-chart-series", fill: color },
      context.root,
    );
    const indices = drawn_indices(points, width);
    const runs = point_runs(points, indices, axis);

    // A scatter series draws no line unless it has one.
    if (format?.line !== undefined) {
      for (const run of runs) draw_series_line(context, group, run, format, color);
    }
    draw_markers(context, group, format?.marker ?? {}, color, runs.flat());
    const placements = point_labels(context, series_index, points, indices, axis, width);
    draw_data_labels(context, series_index, placements, categories);
  });
}

/** Scatter x values: the categories when they are all numbers, otherwise 1, 2, 3… as in Excel. */
function scatter_xs(entry: ChartSeriesView): Array<number | null> {
  const present = entry.categories.filter((category) => category !== null);
  const is_numeric =
    present.length > 0 && present.every((category) => typeof category === "number");

  return entry.values.map((_, index) => {
    if (!is_numeric) return index + 1;
    const category = entry.categories[index];
    return typeof category === "number" ? category : null;
  });
}

function scatter_x_format(series: readonly ChartSeriesView[]): string | null {
  for (const entry of series) {
    const format = entry.categoryFormats.find((code) => code !== null);
    if (format !== undefined) return format;
  }
  return null;
}

/** The plot area's fill and border, under the gridlines and marks. */
function draw_plot_area(context: DrawContext, plot: Box): void {
  const attributes = areaAttributes(context.view.chart.plotArea);
  if (!attributes) return;
  context.svg.element(
    "rect",
    {
      class: "sheetwrite-chart-plot-area",
      x: plot.left,
      y: plot.top,
      width: plot.right - plot.left,
      height: plot.bottom - plot.top,
      ...attributes,
    },
    context.root,
  );
}

/** Major gridlines of a category axis: at every tick mark between and around the categories. */
function draw_category_gridlines(
  context: DrawContext,
  plot: Box,
  count: number,
  vertical: boolean,
): void {
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-category-gridlines", stroke: GRID_LINE_COLOR },
    context.root,
  );
  const length = vertical ? plot.bottom - plot.top : plot.right - plot.left;
  for (let index = 0; index <= count; index += 1) {
    const pixel = (vertical ? plot.top : plot.left) + (index * length) / count;
    context.svg.element("line", grid_line(plot, pixel, vertical), group);
  }
}

function draw_cartesian(context: DrawContext, box: Box): void {
  const { series, chart } = context.view;
  const kind = chart.kind;
  const horizontal = kind === "bar";
  const region = draw_axis_titles(context, box);
  const value_format = valueAxisFormat(chart) ?? {};
  const category_format = categoryAxisFormat(chart);

  // Each plot: one with every series, or a combo chart's per kind and axis.
  const plots = drawn_plots(context.view);
  const primary = value_scale(
    plots.filter((plot) => !plot.secondary),
    series,
    value_format,
  );
  const { min: value_min, max: value_max, bounds, label: value_label } = primary;

  const count = point_count(series);
  const labels = kind === "scatter" ? [] : category_labels(series, count);
  const level_source = series.find((entry) => entry.categories.length > 0);
  const has_tiers =
    kind !== "scatter" &&
    count > 0 &&
    level_source !== undefined &&
    level_source.categoryLevels.length > 0 &&
    chart.axes?.multiLevelLabels !== false;
  const tiers = has_tiers ? category_tiers(level_source, count) : null;
  // A date axis places each category by its date, as Excel's Automatic axis does for dates.
  const dates =
    kind === "scatter" || tiers
      ? null
      : dateSlots(series, count, category_format, (serial, code) =>
          format_value(serial, code, level_source?.numberLocale ?? null),
        );
  const slot_count = dates?.count ?? count;
  const axis_labels = dates?.labels ?? labels;
  // A data table's names sit left of the plot area and its rows under it.
  const table = data_table(context, region.right - region.left);
  const names_right = region.left + (table?.names_width ?? 0);
  const { value: value_text, category: category_text_style } = context.text;

  if (horizontal) {
    // Excel puts the first category next to the origin, at the bottom, and
    // stacks each category's bars from the bottom up. Categories in reverse
    // order runs them from the top, and the value axis crosses there.
    const reverse = category_format?.reverse === true;
    const flip = !reverse;
    const drawn_labels = flip ? axis_labels.toReversed() : axis_labels;
    const drawn_tiers = tiers && flip ? reversed_tiers(tiers, count) : tiers;
    // A deleted axis draws no labels and takes no room; so does Label Position › None.
    const value_hidden = value_format.hidden === true || value_format.labelPosition === "none";
    const category_hidden = category_format?.hidden === true;
    const category_position = category_format?.labelPosition;
    const category_labeled = !category_hidden && category_position !== "none";
    // Label Position › High puts the value labels at the far end of the categories.
    const value_far = value_format.labelPosition === "high" ? !reverse : reverse;
    const category_far = category_position === "high";
    const value_room = value_hidden ? 0 : value_text.line + AXIS_LABEL_GAP;
    const category_width = !category_labeled
      ? 0
      : Math.min(
          Math.max(
            0,
            ...(tiers?.inner ?? labels).map((label) => text_width(label, category_text_style.size)),
          ),
          (region.right - region.left) * CATEGORY_LABEL_MAX_SHARE,
        );
    const outer_width = (tiers?.outer.length ?? 0) * (category_text_style.line + AXIS_LABEL_GAP);
    const label_room = outer_width + category_width + AXIS_LABEL_GAP;
    const left = Math.max(region.left + (category_far ? AXIS_LABEL_GAP : label_room), names_right);
    // The last value label is centered on the plot's right edge, so half of it
    // is past the plot; High category labels take their room there instead.
    const right_of = (widest: number) =>
      region.right - Math.max(widest / 2, category_far ? label_room : 0);
    const value = value_axis_ticks(
      value_min,
      value_max,
      value_label,
      (widest) => right_of(widest) - left,
      true,
      bounds,
      value_text.size,
    );
    const plot = {
      left,
      right: right_of(value.widest),
      top: region.top + (value_far ? value_room : 0),
      // The data table keeps its place under the plot when the value labels move to the top.
      bottom: region.bottom - (value_far && !table ? 0 : value_room) - (table?.height ?? 0),
    };
    if (plot.right - plot.left < MIN_PLOT_SIZE || plot.bottom - plot.top < MIN_PLOT_SIZE) return;

    const axis = { scale: value.scale, start: plot.left, end: plot.right };
    draw_plot_area(context, plot);
    if (category_format?.majorGridlines) draw_category_gridlines(context, plot, slot_count, true);
    draw_value_axis(
      context,
      axis,
      plot,
      false,
      value_hidden ? [] : value.labels,
      value.widest + AXIS_LABEL_GAP,
      value_format,
      value_far,
    );
    const [bars] = plots;
    if (bars) {
      draw_bars(context, axis, plot, true, labels, flip, bars, dates ?? undefined);
    }
    const zero = baseline_pixel(axis);
    if (!category_hidden) draw_baseline(context, plot, zero, true);
    // A deleted category axis draws no labels.
    if (category_labeled && drawn_tiers) {
      const band = (plot.bottom - plot.top) / count;
      const layout = tier_layout(drawn_tiers, band, true, category_width, category_text_style);
      draw_category_tiers(context, drawn_tiers, layout, plot, true);
    } else if (category_labeled) {
      draw_category_labels(context, drawn_labels, plot, true, category_width, {
        axisLine: category_label_line(category_position, zero, plot.left, plot.right),
        far: category_far,
      });
    }
    if (table) {
      const top = plot.bottom + value_text.line + AXIS_LABEL_GAP;
      draw_data_table(context, table, plot, top, labels);
    }
    return;
  }

  const value = value_axis_ticks(
    value_min,
    value_max,
    value_label,
    () => region.bottom - region.top,
    false,
    bounds,
    value_text.size,
  );
  // A combo chart's secondary value axis, at the right: the scale and format
  // of the series on it, under its own Format Axis options.
  const secondary_plots = plots.filter((plot) => plot.secondary);
  const secondary_format = chart.axes?.y2 ?? {};
  const secondary_text = text_style(TEXT_POINTS, secondary_format.text, chart.text);
  const secondary_hidden =
    secondary_format.hidden === true || secondary_format.labelPosition === "none";
  let secondary_ticks: ValueTicks | null = null;
  if (secondary_plots.length > 0) {
    const scale = value_scale(secondary_plots, series, secondary_format);
    secondary_ticks = value_axis_ticks(
      scale.min,
      scale.max,
      scale.label,
      () => region.bottom - region.top,
      false,
      scale.bounds,
      secondary_text.size,
    );
  }
  // Chart Elements › Axes › Secondary Horizontal: the categories again, over the plot.
  const top_categories = secondary_plots.length > 0 && chart.axes?.x2?.hidden === false;
  // Categories in reverse order runs them from the right, and the value axis crosses there.
  const reverse = kind !== "scatter" && category_format?.reverse === true;
  // A deleted axis (Chart Elements › Axes cleared) draws no labels and takes
  // no room; so does Label Position › None.
  const value_hidden = value_format.hidden === true || value_format.labelPosition === "none";
  const category_hidden = category_format?.hidden === true;
  // A scatter chart's X axis is a value axis, which keeps its labels next to the axis.
  const category_position = kind === "scatter" ? undefined : category_format?.labelPosition;
  const category_labeled = !category_hidden && category_position !== "none";
  const category_far = category_position === "high";
  // Label Position › High puts the value labels at the far end of the categories.
  const value_far = value_format.labelPosition === "high" ? !reverse : reverse;
  // Axis position › On tick marks; Excel's area charts have it by default,
  // and columns keep their categories between the tick marks.
  const on_ticks =
    plots.every((entry) => entry.kind !== "column") &&
    (kind === "line" || kind === "area") &&
    (category_format?.onTickMarks ?? kind === "area");
  const value_room = value_hidden ? 0 : value.widest + AXIS_LABEL_GAP;
  const secondary_room =
    secondary_ticks === null || secondary_hidden ? 0 : secondary_ticks.widest + AXIS_LABEL_GAP;
  const drawn_labels = reverse ? axis_labels.toReversed() : axis_labels;
  const drawn_tiers = tiers && reverse ? reversed_tiers(tiers, count) : tiers;
  const left = Math.max(region.left + (value_far ? 0 : value_room), names_right);
  // A scatter chart's x axis is a value axis too: its last label is centered on the plot's right edge.
  const scatter =
    kind === "scatter"
      ? scatter_x_ticks(series, region.right, left, category_format ?? {}, category_text_style.size)
      : null;
  const right =
    region.right -
    (scatter ? scatter.ticks.widest / 2 : value_far ? value_room : 0) -
    secondary_room;
  const max_rotated = (region.bottom - region.top) * CATEGORY_LABEL_MAX_SHARE;
  // A data table's category row takes the place of the category labels.
  const layout =
    drawn_tiers && !table
      ? tier_layout(drawn_tiers, (right - left) / count, false, max_rotated, category_text_style)
      : null;
  const label_room = category_text_style.line + AXIS_LABEL_GAP;
  const below = table
    ? table.height
    : !category_labeled
      ? 0
      : layout
        ? tier_extent(layout)
        : category_far
          ? 0
          : label_room;
  const plot = {
    left,
    right,
    // High category labels sit over the plot, and so does a secondary horizontal axis.
    top:
      region.top +
      Math.max(value_text.size / 2, (category_far && !layout) || top_categories ? label_room : 0),
    bottom: region.bottom - below,
  };
  if (plot.right - plot.left < MIN_PLOT_SIZE || plot.bottom - plot.top < MIN_PLOT_SIZE) return;

  const axis = { scale: value.scale, start: plot.bottom, end: plot.top };
  const secondary_axis = secondary_ticks && {
    scale: secondary_ticks.scale,
    start: plot.bottom,
    end: plot.top,
  };
  draw_plot_area(context, plot);
  if (!scatter && category_format?.majorGridlines) {
    draw_category_gridlines(context, plot, slot_count, false);
  }
  const value_labels = value_hidden ? [] : value.labels;
  draw_value_axis(
    context,
    axis,
    plot,
    true,
    value_labels,
    value_text.line,
    value_format,
    value_far,
  );
  // Excel's secondary axis has its labels at the right and no gridlines by default.
  if (secondary_axis && secondary_ticks) {
    draw_value_axis(
      context,
      secondary_axis,
      plot,
      true,
      secondary_hidden ? [] : secondary_ticks.labels,
      secondary_text.line,
      { ...secondary_format, majorGridlines: secondary_format.majorGridlines === true },
      true,
      secondary_text,
    );
  }

  if (scatter) {
    draw_scatter(context, axis, plot, scatter, category_format);
  } else {
    const band = (plot.right - plot.left) / Math.max(1, slot_count);
    const tick_step = (plot.right - plot.left) / Math.max(1, slot_count - 1);
    const x_of = (position: number) =>
      plot.left + (on_ticks ? position * tick_step : (position + 0.5) * band);
    const slot_of = (index: number) => dates?.positions[index] ?? index;
    // The plots in Excel's order: areas behind columns behind lines.
    for (const entry of plots) {
      const plot_axis = (entry.secondary ? secondary_axis : null) ?? axis;
      if (entry.kind === "column") {
        draw_bars(context, plot_axis, plot, false, labels, reverse, entry, dates ?? undefined);
        continue;
      }
      const plotted = entry.members.map((series_index, member) => {
        const values = series[series_index]?.values ?? [];
        return {
          index: series_index,
          xs: values.map((_, index) =>
            x_of(reverse ? slot_count - 1 - slot_of(index) : slot_of(index)),
          ),
          values: entry.stacks?.tops[member] ?? values,
          ...(entry.stacks && entry.kind === "area" ? { bases: entry.stacks.bases[member] } : {}),
        };
      });
      draw_lines(context, plot_axis, plot, plotted, entry.kind === "area", labels);
    }
  }

  if (top_categories) {
    draw_category_labels(context, drawn_labels, plot, false, 0, {
      onTicks: on_ticks,
      axisLine: plot.top,
      far: true,
    });
  }
  const zero = baseline_pixel(axis);
  if (!category_hidden) draw_baseline(context, plot, zero, false);
  if (table) draw_data_table(context, table, plot, plot.bottom, labels, reverse);
  else if (!category_labeled) return;
  else if (drawn_tiers && layout) draw_category_tiers(context, drawn_tiers, layout, plot, false);
  else {
    draw_category_labels(context, drawn_labels, plot, false, 0, {
      onTicks: on_ticks,
      axisLine: category_label_line(category_position, zero, plot.bottom, plot.top),
      far: category_far,
    });
  }
}

/** The x values of a scatter chart and the ticks of its horizontal value axis. */
interface ScatterX {
  values: Array<Array<number | null>>;
  ticks: ValueTicks;
}

/**
 * Scatter x ticks for a plot that starts at `left` and leaves half the last
 * label before `right`; `format` holds the X axis's bounds, unit and number
 * format, and labels are `font_size` pixels.
 */
function scatter_x_ticks(
  series: readonly ChartSeriesView[],
  right: number,
  left: number,
  format: Readonly<ChartAxis>,
  font_size: number,
): ScatterX {
  const values = series.map(scatter_xs);
  let min = Number.POSITIVE_INFINITY;
  let max = Number.NEGATIVE_INFINITY;
  for (const value of values.flat()) {
    if (value === null || !Number.isFinite(value)) continue;
    min = Math.min(min, value);
    max = Math.max(max, value);
  }

  const code = format.numberFormat ?? scatter_x_format(series);
  const locale = series[0]?.numberLocale ?? null;
  const ticks = value_axis_ticks(
    min,
    max,
    (tick) => format_value(tick, code, locale),
    (widest) => right - widest / 2 - left,
    true,
    format,
    font_size,
  );
  return { values, ticks };
}

function draw_scatter(
  context: DrawContext,
  axis: Axis,
  plot: Box,
  x: ScatterX,
  format: Readonly<ChartAxis> | undefined,
): void {
  const x_axis = { scale: x.ticks.scale, start: plot.left, end: plot.right };
  const stride = label_stride(x_axis, x.ticks.widest + AXIS_LABEL_GAP);
  if (format?.minorGridlines) draw_minor_gridlines(context, x_axis, plot, false);
  if (format?.majorGridlines) {
    const gridlines = context.svg.element(
      "g",
      { class: "sheetwrite-chart-category-gridlines", stroke: GRID_LINE_COLOR },
      context.root,
    );
    for (const tick of x_axis.scale.ticks) {
      context.svg.element("line", grid_line(plot, axis_pixel(x_axis, tick), false), gridlines);
    }
  }
  const style = context.text.category;
  const group = context.svg.element(
    "g",
    { class: "sheetwrite-chart-category-axis", ...style.attributes },
    context.root,
  );
  // The lowest y label ends AXIS_LABEL_GAP left of the plot at its bottom
  // edge, so a first x label centered on that corner would run into it. As
  // other chart libraries do, the first x label starts at the plot's left
  // edge instead, and is left out when that would reach the next x label.
  const ticks = x_axis.scale.ticks;
  const next_tick = ticks[stride];
  const next_left =
    next_tick === undefined
      ? Number.POSITIVE_INFINITY
      : axis_pixel(x_axis, next_tick) - text_width(x.ticks.labels[stride] ?? "", style.size) / 2;
  const first_fits =
    plot.left + text_width(x.ticks.labels[0] ?? "", style.size) + AXIS_LABEL_GAP <= next_left;
  ticks.forEach((tick, index) => {
    if (index % stride !== 0 || (index === 0 && !first_fits)) return;
    context.svg.text(
      x.ticks.labels[index] ?? "",
      {
        x: index === 0 ? plot.left : axis_pixel(x_axis, tick),
        y: plot.bottom + AXIS_LABEL_GAP + style.size,
        "text-anchor": index === 0 ? "start" : "middle",
      },
      group,
    );
  });

  const plotted = context.view.series.map((entry, series_index) => ({
    xs: (x.values[series_index] ?? []).map((value) =>
      value === null ? Number.NaN : axis_pixel(x_axis, value),
    ),
    values: entry.values,
  }));
  // Category labels only feed data labels, so a chart without labels skips formatting them.
  const { series, chart } = context.view;
  const labelled = series.some((_, index) => showsLabels(seriesLabels(chart, index)));
  const categories = labelled ? category_labels(series, point_count(series)) : [];
  draw_points(context, axis, plot, plotted, categories);
}

/** The category axis line, drawn at value zero so negative values fall below it. */
function draw_baseline(context: DrawContext, plot: Box, pixel: number, vertical: boolean): void {
  const ends = vertical
    ? { x1: pixel, x2: pixel, y1: plot.top, y2: plot.bottom }
    : { x1: plot.left, x2: plot.right, y1: pixel, y2: pixel };
  context.svg.element(
    "line",
    // Excel's category axis line is the light grey of its gridlines.
    { class: "sheetwrite-chart-baseline", ...ends, stroke: GRID_LINE_COLOR },
    context.root,
  );
}

function polar(
  center_x: number,
  center_y: number,
  radius: number,
  angle: number,
): [number, number] {
  return [center_x + radius * Math.cos(angle), center_y + radius * Math.sin(angle)];
}

/**
 * Path of one slice from `start` to `end`, in radians clockwise from
 * 3 o'clock, as `polar` measures them. `inner > 0` cuts a doughnut hole.
 */
function slice_path(
  center_x: number,
  center_y: number,
  outer: number,
  inner: number,
  start: number,
  end: number,
): string {
  const large_arc = end - start > Math.PI ? 1 : 0;
  const [outer_start_x, outer_start_y] = polar(center_x, center_y, outer, start);
  const [outer_end_x, outer_end_y] = polar(center_x, center_y, outer, end);
  const outer_arc = `M${outer_start_x} ${outer_start_y}A${outer} ${outer} 0 ${large_arc} 1 ${outer_end_x} ${outer_end_y}`;

  if (inner <= 0) return `${outer_arc}L${center_x} ${center_y}Z`;

  const [inner_end_x, inner_end_y] = polar(center_x, center_y, inner, end);
  const [inner_start_x, inner_start_y] = polar(center_x, center_y, inner, start);
  return `${outer_arc}L${inner_end_x} ${inner_end_y}A${inner} ${inner} 0 ${large_arc} 0 ${inner_start_x} ${inner_start_y}Z`;
}

/** A full ring: an arc cannot start and end at one point, so a single slice is two circles. */
function ring_path(center_x: number, center_y: number, outer: number, inner: number): string {
  const circle = (radius: number) =>
    `M${center_x - radius} ${center_y}a${radius} ${radius} 0 1 0 ${radius * 2} 0a${radius} ${radius} 0 1 0 ${-radius * 2} 0Z`;
  return inner > 0 ? `${circle(outer)}${circle(inner)}` : circle(outer);
}

/**
 * The distance of a slice label from the center at its Label Position, and
 * whether it sits outside the slice. Best Fit, the default, is inside.
 */
function slice_label_radius(
  position: string | undefined,
  radius: number,
  inner: number,
): { distance: number; outside: boolean } {
  if (position === "outsideEnd") return { distance: radius + LABEL_OFFSET, outside: true };
  if (inner > 0) return { distance: (radius + inner) / 2, outside: false };
  if (position === "insideEnd") return { distance: radius * INSIDE_END_SHARE, outside: false };
  if (position === "center") return { distance: radius / 2, outside: false };
  return { distance: radius * PIE_LABEL_RADIUS_SHARE, outside: false };
}

function draw_pie(context: DrawContext, box: Box): void {
  const { chart } = context.view;
  // A pie draws its first series; a doughnut draws a ring per series, the first innermost.
  const rings = chart.kind === "doughnut" ? context.view.series : context.view.series.slice(0, 1);
  const first = rings[0];
  if (!first) return;

  // Excel's plot area leaves a margin around the pie inside the space it has, and more
  // for labels that may sit outside the slices.
  const outer_labels = rings.some((_, index) => {
    const labels = seriesLabels(chart, index);
    return (
      showsLabels(labels) &&
      (labels?.position === undefined ||
        labels.position === "bestFit" ||
        labels.position === "outsideEnd")
    );
  });
  const radius =
    Math.min(box.right - box.left, box.bottom - box.top) / 2 -
    PIE_MARGIN -
    (outer_labels ? PIE_LABEL_ROOM : 0);
  if (radius * 2 < MIN_PLOT_SIZE) return;

  const center_x = (box.left + box.right) / 2;
  const center_y = (box.top + box.bottom) / 2;
  draw_plot_area(context, {
    left: center_x - radius,
    right: center_x + radius,
    top: center_y - radius,
    bottom: center_y + radius,
  });
  const hole =
    chart.kind === "doughnut"
      ? (radius * (chart.holeSize ?? CHART_AUTOMATIC_HOLE_SIZE)) / PERCENT_SCALE
      : 0;
  const ring_width = (radius - hole) / rings.length;
  const labels = category_labels([first], first.values.length);
  const group = context.svg.element("g", { class: "sheetwrite-chart-series" }, context.root);

  rings.forEach((series, series_index) => {
    const inner = hole + series_index * ring_width;
    const outer = inner + ring_width;
    // Excel draws a negative slice by its size, so the sign does not remove it.
    const magnitudes = series.values.map((value) => (value === null ? 0 : Math.abs(value)));
    const total = magnitudes.reduce((sum, value) => sum + value, 0);
    if (total <= 0) return;

    // Only data labels show text: Excel draws no automatic labels on a pie.
    const data_labels = seriesLabels(chart, series_index);
    const label_group = showsLabels(data_labels)
      ? context.svg.element(
          "g",
          {
            class: "sheetwrite-chart-data-labels",
            "text-anchor": "middle",
            "dominant-baseline": "central",
            ...text_style(TEXT_POINTS, data_labels?.text, chart.dataLabels?.text, chart.text)
              .attributes,
          },
          context.root,
        )
      : null;
    const label_radius = slice_label_radius(data_labels?.position, outer, inner);
    const border = strokeAttributes(
      chart.series[series_index]?.line,
      BACKGROUND_COLOR,
      CHART_AUTOMATIC_SLICE_BORDER_POINTS * POINTS_TO_PIXELS,
    );
    let angle = -Math.PI / 2;

    magnitudes.forEach((magnitude, index) => {
      if (magnitude === 0) return;

      const sweep = (magnitude / total) * Math.PI * 2;
      const is_whole = magnitude === total;
      context.svg.element(
        "path",
        {
          class: "sheetwrite-chart-slice",
          d: is_whole
            ? ring_path(center_x, center_y, outer, inner)
            : slice_path(center_x, center_y, outer, inner, angle, angle + sweep),
          fill: seriesColor(chart, index),
          "fill-rule": "evenodd",
          ...border,
        },
        group,
      );

      if (label_group && data_labels && sweep >= MIN_LABELED_SLICE_ANGLE) {
        const middle = is_whole ? -Math.PI / 2 : angle + sweep / 2;
        const [x, y] = polar(center_x, center_y, label_radius.distance, middle);
        const text = labelText(data_labels, series, index, labels[index] ?? "", magnitude / total);
        const anchor = label_radius.outside ? (Math.cos(middle) < 0 ? "end" : "start") : "middle";
        context.svg.text(
          text,
          { x, y, ...(anchor === "middle" ? {} : { "text-anchor": anchor }) },
          label_group,
        );
      }

      angle += sweep;
    });
  });
}

/**
 * A radar chart, as Excel 16.0.20625 draws one: the categories round from
 * the top, clockwise (anticlockwise with Categories in reverse order), the
 * axis minimum at the centre, a polygon gridline at each value tick above it
 * and minor ones between, the value labels up the first category's spoke and
 * the category labels past the outer polygon's corners. Excel draws spokes
 * only as the value axis's line, which it leaves off. Each series is a closed
 * line through its points, broken at a blank, or on a Filled Radar a filled
 * shape, a later series over an earlier one.
 */
function draw_radar(context: DrawContext, box: Box): void {
  const { chart, series } = context.view;
  const count = point_count(series);
  if (count === 0) return;
  const labels = category_labels(series, count);
  const value_format = valueAxisFormat(chart) ?? {};
  const category_format = categoryAxisFormat(chart);
  // A deleted category axis, or Label Position › None, keeps the web but draws no labels.
  const category_hidden =
    category_format?.hidden === true || category_format?.labelPosition === "none";
  const { value: value_text, category: category_text_style } = context.text;
  const widest = category_hidden
    ? 0
    : Math.max(0, ...labels.map((label) => text_width(label, category_text_style.size)));
  const label_room = category_hidden ? 0 : category_text_style.line + AXIS_LABEL_GAP;
  const radius = Math.min(
    (box.right - box.left) / 2 - widest - AXIS_LABEL_GAP,
    (box.bottom - box.top) / 2 - label_room,
  );
  if (radius * 2 < MIN_PLOT_SIZE) return;
  const center_x = (box.left + box.right) / 2;
  const center_y = (box.top + box.bottom) / 2;
  draw_plot_area(context, {
    left: center_x - radius,
    right: center_x + radius,
    top: center_y - radius,
    bottom: center_y + radius,
  });

  // Excel's radar axis ends at the first tick past the data, without
  // headroom, also when Units › Major sets the ticks: a maximum of 8 in
  // steps of 3 gets an axis to 9.
  const range = value_range(series);
  const tick_count = Math.min(MAX_AUTOMATIC_STEPS, max_tick_count(radius, RADAR_TICK_SPACING));
  const automatic = tickScale(
    Math.min(0, range.min),
    Math.max(0, range.max),
    tick_count,
    true,
    false,
  );
  const { majorUnit: unit, max: fixed_max } = value_format;
  const low = value_format.min ?? automatic.min;
  const bounds =
    unit !== undefined && unit > 0 && fixed_max === undefined
      ? { ...value_format, max: low + Math.ceil((range.max - low) / unit) * unit }
      : value_format;
  const source_format = value_axis_format(series);
  const format = value_format.numberFormat ?? source_format.format;
  const ticks = value_ticks(
    boundedTickScale(automatic, bounds, tick_count),
    (tick) => format_value(tick, format, source_format.locale),
    value_text.size,
  );
  const { scale } = ticks;
  const span = scale.max - scale.min || 1;
  const radius_of = (value: number) => ((value - scale.min) / span) * radius;
  const turn = category_format?.reverse === true ? -1 : 1;
  const angle_of = (index: number) => -Math.PI / 2 + (turn * index * 2 * Math.PI) / count;
  const point_at = (index: number, value: number) =>
    polar(center_x, center_y, radius_of(value), angle_of(index));
  const polygon = (value: number) =>
    `${Array.from({ length: count }, (_, index) => point_at(index, value))
      .map(([x, y], index) => `${index === 0 ? "M" : "L"}${x} ${y}`)
      .join("")}Z`;

  const grid = context.svg.element(
    "g",
    { class: "sheetwrite-chart-radar-grid", fill: "none", stroke: GRID_LINE_COLOR },
    context.root,
  );
  if (value_format.minorGridlines === true) {
    let d = "";
    for (const tick of scale.ticks.slice(0, -1)) {
      for (let minor = 1; minor < MINOR_STEPS; minor += 1) {
        d += polygon(tick + (scale.step * minor) / MINOR_STEPS);
      }
    }
    context.svg.element(
      "path",
      { class: "sheetwrite-chart-minor-gridlines", d, "stroke-opacity": 0.5 },
      grid,
    );
  }
  if (value_format.majorGridlines !== false) {
    let d = "";
    for (const tick of scale.ticks) if (tick !== scale.min) d += polygon(tick);
    context.svg.element("path", { d }, grid);
  }

  if (!category_hidden) {
    const axis = context.svg.element(
      "g",
      { class: "sheetwrite-chart-category-axis", ...category_text_style.attributes },
      context.root,
    );
    labels.forEach((label, index) => {
      const angle = angle_of(index);
      const [x, y] = polar(center_x, center_y, radius + AXIS_LABEL_GAP, angle);
      const across = Math.cos(angle);
      const along = Math.sin(angle);
      context.svg.text(
        label,
        {
          x,
          y,
          "text-anchor":
            Math.abs(across) < RADAR_LABEL_ALIGN ? "middle" : across > 0 ? "start" : "end",
          "dominant-baseline":
            along < -1 + RADAR_LABEL_ALIGN
              ? "text-after-edge"
              : along > 1 - RADAR_LABEL_ALIGN
                ? "text-before-edge"
                : "central",
        },
        axis,
      );
    });
  }

  const filled = chart.radarFilled === true;
  series.forEach((entry, series_index) => {
    const format = chart.series[series_index];
    const color = seriesColor(chart, series_index);
    const group = context.svg.element("g", { class: "sheetwrite-chart-series" }, context.root);
    const points: Array<[number, number]> = [];
    const runs: Array<Array<[number, number]>> = [[]];
    const placements: LabelPlacement[] = [];
    for (let index = 0; index < count; index += 1) {
      const value = entry.values[index] ?? null;
      if (value === null || !Number.isFinite(value)) {
        runs.push([]);
        continue;
      }
      const point = point_at(index, value);
      points.push(point);
      runs.at(-1)?.push(point);
      // A label sits just past its point, along the spoke.
      const [x, y] = polar(
        center_x,
        center_y,
        radius_of(value) + LABEL_OFFSET + context.text.labels.size / 2,
        angle_of(index),
      );
      placements.push({ index, x, y, anchor: "middle" });
    }
    if (filled) {
      if (points.length > 0) {
        context.svg.element(
          "path",
          {
            class: "sheetwrite-chart-area",
            d: `${path_data(points)}Z`,
            fill: format?.fill === undefined ? color : chartCssColor(format.fill),
            ...strokeAttributes(format?.line, null),
          },
          group,
        );
      }
    } else {
      // Without a blank, the line closes back to the first point.
      const whole = runs.length === 1 && points.length === count;
      for (const run of whole ? [[...points, ...points.slice(0, 1)]] : runs) {
        if (run.length > 1) draw_series_line(context, group, run, format, color);
      }
      if (format?.marker !== undefined) {
        draw_markers(context, group, format.marker, swatch_color(chart, series_index), points);
      }
    }
    if (showsLabels(seriesLabels(chart, series_index))) {
      draw_data_labels(context, series_index, placements, labels);
    }
  });

  // The value labels sit left of the first spoke, at their ticks, over a
  // Filled Radar's shapes as in Excel. A deleted value axis, or Label
  // Position › None, keeps the polygons but draws no labels.
  if (value_format.hidden !== true && value_format.labelPosition !== "none") {
    const axis = context.svg.element(
      "g",
      {
        class: "sheetwrite-chart-value-axis",
        "text-anchor": "end",
        "dominant-baseline": "central",
        ...value_text.attributes,
      },
      context.root,
    );
    scale.ticks.forEach((tick, index) => {
      const [, y] = point_at(0, tick);
      context.svg.text(ticks.labels[index] ?? "", { x: center_x - AXIS_LABEL_GAP, y }, axis);
    });
  }
}

/**
 * Draws a chart view as a standalone SVG element of `size` CSS pixels.
 *
 * Series colors are Excel's: the theme accents in turn, then darker and
 * lighter variations of them, or the chart's palette and format, where
 * `accent1` to `accent6` read the six accents. An accent reads
 * `--sheetwrite-chart-1` to `-6` when the page sets them, else the
 * workbook theme's accent from `options.themeColors`, else Excel's default
 * Office theme. Text reads the grid theme variables, so the chart follows the
 * page's theme. It reads no cells and keeps no state. It needs a loaded engine:
 * wait for `createGrid`, or for `initSheetwrite()` on a page without a grid.
 *
 * @example
 * ```ts
 * import type { ChartView } from "@sheetwrite/charts";
 * import { renderChartSvg } from "@sheetwrite/charts/svg";
 *
 * function showChart(host: HTMLElement, view: ChartView) {
 *   host.replaceChildren(renderChartSvg(view, { width: 320, height: 200 }));
 * }
 * ```
 *
 * @returns A new `<svg>` element with a `<title>` and `<desc>` naming the chart,
 *   not yet attached to any document.
 */
export function renderChartSvg(
  view: ChartView,
  size: ChartSize,
  options: ChartSvgOptions = {},
): SVGSVGElement {
  const svg = new SvgBuilder(options.document ?? document);
  const width = Math.max(0, size.width);
  const height = Math.max(0, size.height);
  const root = svg.element("svg", {
    class: "sheetwrite-chart",
    "data-kind": view.chart.kind,
    width,
    height,
    viewBox: `0 0 ${width} ${height}`,
    role: "img",
    fill: TEXT_COLOR,
    style: "font: var(--sheetwrite-font); overflow: hidden",
  });

  svg.element("title", {}, root).textContent = chart_name(view);
  svg.element("desc", {}, root).textContent = chart_description(view);

  setChartThemeColors(root, options.themeColors);
  const context: DrawContext = { svg, root, view, text: chart_texts(view.chart) };
  // Excel draws a thin grey border around the chart area unless its format has another.
  const chart_area = view.chart.chartArea;
  const border = strokeAttributes(chart_area?.line, GRID_LINE_COLOR, CHART_AREA_BORDER_WIDTH);
  // The border is stroked inside the chart's edge, which clips anything past it.
  const inset = border.stroke === "none" ? 0 : Number(border["stroke-width"] ?? 0) / 2;
  svg.element(
    "rect",
    {
      class: "sheetwrite-chart-chart-area",
      x: inset,
      y: inset,
      width: Math.max(0, width - 2 * inset),
      height: Math.max(0, height - 2 * inset),
      ...areaAttributes(chart_area ?? {}),
      ...border,
    },
    root,
  );
  // Controls the host draws over the chart's edges keep the chart's parts clear of them.
  const { top = 0, bottom = 0 } = options.reserve ?? {};
  let box: Box = {
    left: OUTER_PADDING,
    top: Math.max(OUTER_PADDING, top + AXIS_LABEL_GAP),
    right: width - OUTER_PADDING,
    bottom: height - Math.max(OUTER_PADDING, bottom + AXIS_LABEL_GAP),
  };
  box = draw_title(context, box);
  box = draw_notes(context, box);
  box = draw_legend(context, box);

  if (is_round(view.chart.kind)) draw_pie(context, box);
  else if (view.chart.kind === "radar") draw_radar(context, box);
  else draw_cartesian(context, box);
  // An overlaid legend sits in front of the plot, as Excel draws it.
  const legend = view.chart.legendOverlay ? root.querySelector(".sheetwrite-chart-legend") : null;
  if (legend) root.appendChild(legend);

  return root;
}
