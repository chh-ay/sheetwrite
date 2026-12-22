import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import {
  dataProperties,
  hasControlCharacters,
  NUL_CHARACTER,
  sanitizeRange,
} from "./plain-data.js";
import { moveIndex, remapSpan } from "./store/ranges.js";
import type { CellScalar } from "./types/cell.js";
import type {
  ChartAnchor,
  ChartDefinition,
  ChartKind,
  ChartLiteral,
  ChartPivotSeries,
  ChartRange,
  ChartColors,
  ChartSeries,
  ChartSource,
} from "./types/chart.js";
import type { Range, SheetId } from "./types/coordinates.js";

/** Charts one worksheet may own. */
export const MAX_CHARTS_PER_SHEET = 100;
/** Series one chart may plot. */
export const MAX_CHART_SERIES = 32;
/** Series formats of one chart over a pivot, those of items not shown now included. */
const MAX_PIVOT_SERIES_FORMATS = 1024;
/** Items one such format names: one per column field of the pivot. */
const MAX_PIVOT_SERIES_ITEMS = 256;
/**
 * Most points resolved per series range. Cells are read in row-major order and
 * cells past this count are dropped; the series view reports `truncated`.
 */
export const MAX_CHART_POINTS = 10_000;
/** Stable chart identifier ceiling. */
const MAX_CHART_ID_LENGTH = 128;
/** Title, axis-title, and series-name ceiling; Excel's chart text limit. */
const MAX_CHART_TEXT_LENGTH = 255;
/** Anchor offset and size ceiling in CSS pixels; the largest canvas edge browsers allocate. */
const MAX_CHART_PIXELS = 32_767;

/** Every chart kind with the name the UI shows for it. */
export const CHART_KIND_LABELS: Readonly<Record<ChartKind, string>> = {
  column: "Column",
  bar: "Bar",
  line: "Line",
  area: "Area",
  pie: "Pie",
  doughnut: "Doughnut",
  scatter: "Scatter",
  radar: "Radar",
};

/** The kinds whose series can each take their own kind and the secondary axis (Change Chart Type › Combo). */
const COMBO_KINDS: Readonly<Partial<Record<ChartKind, true>>> = {
  column: true,
  line: true,
  area: true,
};

/**
 * The kind series `index` of `chart` draws as: its own `kind` in a column,
 * line or area chart (Excel's combo charts), else the chart's.
 */
export function chartSeriesKind(
  chart: Pick<ChartDefinition, "kind"> & { readonly series: readonly Pick<ChartSeries, "kind">[] },
  index: number,
): ChartKind {
  return (COMBO_KINDS[chart.kind] ? chart.series[index]?.kind : undefined) ?? chart.kind;
}

/**
 * One plot of a chart, as Excel's chart groups (`c:barChart`, `c:lineChart`
 * …): the series of one kind on one value axis, by index, and their Stacked
 * or 100% Stacked type.
 */
export interface ChartPlot {
  readonly kind: ChartKind;
  readonly grouping: ChartDefinition["grouping"];
  /** Whether the plot reads the secondary axes of a combo chart. */
  readonly secondary: boolean;
  readonly members: readonly number[];
}

/** The order Excel draws, lists in the legend and saves a combo chart's plots in. */
const PLOT_ORDER: Readonly<Partial<Record<ChartKind, number>>> = { area: 0, column: 1, line: 2 };

/**
 * The plots of `chart`: one with every series, or for a combo chart one per
 * kind and axis. Excel draws them areas first, then columns, then lines, the
 * primary axis's before the secondary's of each kind, and lists the legend
 * and saves the plots in that order. A plot's grouping is its first series's.
 */
export function chartPlots(
  chart: Pick<ChartDefinition, "kind" | "grouping"> & {
    readonly series: readonly Pick<ChartSeries, "kind" | "grouping" | "secondaryAxis">[];
  },
): ChartPlot[] {
  if (!COMBO_KINDS[chart.kind]) {
    return [
      {
        kind: chart.kind,
        grouping: chart.grouping,
        secondary: false,
        members: chart.series.map((_, index) => index),
      },
    ];
  }
  const plots: {
    kind: ChartKind;
    grouping: ChartPlot["grouping"];
    secondary: boolean;
    members: number[];
  }[] = [];
  chart.series.forEach((series, index) => {
    const kind = series.kind ?? chart.kind;
    const secondary = series.secondaryAxis === true;
    const plot = plots.find((entry) => entry.kind === kind && entry.secondary === secondary);
    if (plot) plot.members.push(index);
    else {
      const grouping = series.kind === undefined ? chart.grouping : series.grouping;
      plots.push({ kind, grouping, secondary, members: [index] });
    }
  });
  if (plots.length === 0) {
    return [{ kind: chart.kind, grouping: chart.grouping, secondary: false, members: [] }];
  }
  // Sorts the local array in place: core's docs build has no ES2023 `toSorted`.
  return plots.sort(
    (left, right) =>
      (PLOT_ORDER[left.kind] ?? 0) - (PLOT_ORDER[right.kind] ?? 0) ||
      Number(left.secondary) - Number(right.secondary),
  );
}

/**
 * The series of a column, bar, line, area or scatter chart with `count`
 * series in the order its legend lists them, as Excel 16.0.20625 lists them.
 * A clustered bar chart without Categories in reverse order lists them
 * bottom up, as its bars run. A stacked column, line or area plot lists its
 * series bottom up in a legend at the side, as they stack; a stacked bar
 * chart's run left to right. A combo chart lists its plots in their order.
 */
export function chartLegendOrder(
  chart: Pick<ChartDefinition, "kind" | "grouping" | "legend" | "axes"> & {
    readonly series: readonly Pick<ChartSeries, "kind" | "grouping" | "secondaryAxis">[];
  },
  count: number,
): number[] {
  const side = chart.legend === "right" || chart.legend === "left" || chart.legend === "topRight";
  const plots = chartPlots({
    ...chart,
    series: Array.from({ length: count }, (_, index) => chart.series[index] ?? {}),
  });
  return plots.flatMap(({ kind, grouping, members }) => {
    const stacked = grouping !== undefined && kind !== "scatter";
    const bottom_up = stacked
      ? side && kind !== "bar"
      : kind === "bar" && chart.axes?.y?.reverse !== true;
    return bottom_up ? [...members].reverse() : members;
  });
}

/** Whether `chart` is a combo chart: a series of its own kind, or one on the secondary axis. */
export function isComboChart(chart: Parameters<typeof chartPlots>[0]): boolean {
  return (
    COMBO_KINDS[chart.kind] === true &&
    chart.series.some((series) => series.kind !== undefined || series.secondaryAxis === true)
  );
}

/** Copies a valid field value, or returns null when it is invalid. */
type FieldCheck = (value: unknown) => unknown;
type FieldChecks = Readonly<Record<string, FieldCheck>>;

/** Excel's widest line, in points. */
const MAX_LINE_POINTS = 1584;
/** Excel's smallest and largest marker sizes, in points. */
const MIN_MARKER_POINTS = 2;
const MAX_MARKER_POINTS = 72;
/** The largest `xsd:unsignedInt`. */
const MAX_STYLE_ID = 0xffff_ffff;
/** ECMA-376's `c:style` runs from 1 to 48. */
const MAX_LEGACY_STYLE = 48;
/** Excel's Gap Width runs from 0 to 500%. */
const MAX_GAP_WIDTH = 500;
/** Excel's Series Overlap runs from -100 to 100%. */
const MAX_OVERLAP = 100;
/** Excel's Doughnut Hole Size runs from 1 to 90%. */
const MAX_HOLE_SIZE = 90;
/** Excel's font sizes run from 1 to 400 points. */
const MAX_FONT_POINTS = 400;
const CHART_COLOR = /^(?:#[\da-f]{6}|accent[1-6])$/i;
/** Every `ChartColors` palette, in the order of Chart Design › Change Colors. */
export const CHART_PALETTES: readonly ChartColors[] = [
  "colorful2",
  "colorful3",
  "colorful4",
  ...Array.from({ length: 13 }, (_, index) => `monochromatic${index + 1}` as ChartColors),
];

const one_of =
  (values: readonly unknown[]): FieldCheck =>
  (value) =>
    values.includes(value) ? value : null;
const flag: FieldCheck = (value) => (typeof value === "boolean" ? value : null);
const color: FieldCheck = (value) =>
  value === "none" || (typeof value === "string" && CHART_COLOR.test(value)) ? value : null;
const format_code: FieldCheck = (value) => (valid_chart_text(value) && value !== "" ? value : null);
const text = record({
  size: (value) =>
    typeof value === "number" && value >= 1 && value <= MAX_FONT_POINTS ? value : null,
  color: (value) => (value !== "none" ? color(value) : null),
  bold: flag,
  italic: flag,
});
/** Deleted legend entries: ascending indices of series or slices, a fresh copy. */
const legend_entries: FieldCheck = (value) => {
  if (!Array.isArray(value) || value.length > MAX_CHART_POINTS) return null;
  const entries: number[] = [];
  for (const entry of value) {
    if (!Number.isInteger(entry) || entry < (entries.at(-1) ?? -1) + 1 || entry >= MAX_CHART_POINTS)
      return null;
    entries.push(entry);
  }
  return entries;
};

/** Copy the fields of `source` that `checks` names; false when one is invalid. */
function copy_fields(
  source: Record<string, unknown>,
  checks: FieldChecks,
  target: object,
): boolean {
  for (const key in checks) {
    if (source[key] === undefined) continue;
    const value = checks[key]?.(source[key]);
    if (value === null) return false;
    (target as Record<string, unknown>)[key] = value;
  }
  return true;
}

/** A check that copies an object holding only the fields of `checks`. */
function record(checks: FieldChecks, valid = (_copy: Record<string, number>) => true): FieldCheck {
  const keys = new Set(Object.keys(checks));
  return (value) => {
    const source = dataProperties(value, keys);
    const copy = {};
    return source && copy_fields(source, checks, copy) && valid(copy) ? copy : null;
  };
}

const line = record({
  color,
  width: (value) =>
    typeof value === "number" && value >= 0 && value <= MAX_LINE_POINTS ? value : null,
  dash: one_of([
    "solid",
    "roundDot",
    "squareDot",
    "dash",
    "dashDot",
    "longDash",
    "longDashDot",
    "longDashDotDot",
  ]),
  cap: one_of(["flat", "square", "round"]),
  join: one_of(["round", "bevel", "miter"]),
  compound: one_of(["single", "double", "thickThin", "thinThick", "triple"]),
});
const SHAPE_CHECKS: FieldChecks = { fill: color, line };
const shape = record(SHAPE_CHECKS);
const data_labels = record({
  value: flag,
  category: flag,
  seriesName: flag,
  percent: flag,
  position: one_of([
    "center",
    "insideEnd",
    "insideBase",
    "outsideEnd",
    "left",
    "right",
    "above",
    "below",
    "bestFit",
  ]),
  numberFormat: format_code,
  text,
});
const axis = record(
  {
    min: (value) => (Number.isFinite(value) ? value : null),
    max: (value) => (Number.isFinite(value) ? value : null),
    majorUnit: (value) =>
      typeof value === "number" && value > 0 && value < Infinity ? value : null,
    numberFormat: format_code,
    majorGridlines: flag,
    minorGridlines: flag,
    reverse: flag,
    hidden: flag,
    onTickMarks: flag,
    type: one_of(["text", "date"]),
    labelPosition: one_of(["low", "high", "none"]),
    text,
  },
  ({ min, max }) => min === undefined || max === undefined || min < max,
);
const SERIES_FORMAT_CHECKS: FieldChecks = {
  ...SHAPE_CHECKS,
  marker: record({
    symbol: one_of([
      "none",
      "circle",
      "square",
      "diamond",
      "triangle",
      "x",
      "star",
      "dash",
      "dot",
      "plus",
    ]),
    size: (value) =>
      typeof value === "number" &&
      Number.isInteger(value) &&
      value >= MIN_MARKER_POINTS &&
      value <= MAX_MARKER_POINTS
        ? value
        : null,
    fill: color,
    line,
  }),
  smooth: flag,
  dataLabels: data_labels,
  kind: one_of(["column", "line", "area"]),
  grouping: one_of(["stacked", "percentStacked"]),
  secondaryAxis: flag,
};
const CHART_FORMAT_CHECKS: FieldChecks = {
  dataLabels: data_labels,
  dataTable: record({
    legendKeys: flag,
    horizontalBorders: flag,
    verticalBorders: flag,
    outline: flag,
  }),
  colors: one_of(CHART_PALETTES),
  // An `xsd:unsignedInt`, as the Chart Style part's `id`.
  style: (value) =>
    Number.isInteger(value) && (value as number) >= 0 && (value as number) <= MAX_STYLE_ID
      ? value
      : null,
  legacyStyle: (value) =>
    Number.isInteger(value) && (value as number) >= 1 && (value as number) <= MAX_LEGACY_STYLE
      ? value
      : null,
  text,
  titleText: text,
  legendText: text,
  chartArea: shape,
  legendOverlay: flag,
  gapWidth: (value) =>
    Number.isInteger(value) && (value as number) >= 0 && (value as number) <= MAX_GAP_WIDTH
      ? value
      : null,
  overlap: (value) =>
    Number.isInteger(value) && Math.abs(value as number) <= MAX_OVERLAP ? value : null,
  grouping: one_of(["stacked", "percentStacked"]),
  radarFilled: flag,
  holeSize: (value) =>
    Number.isInteger(value) && (value as number) >= 1 && (value as number) <= MAX_HOLE_SIZE
      ? value
      : null,
  deletedLegendEntries: legend_entries,
  plotArea: shape,
};

const LEGEND_POSITIONS: ReadonlySet<unknown> = new Set([
  "none",
  "top",
  "right",
  "bottom",
  "left",
  "topRight",
]);
const CHART_KEYS = new Set([
  "id",
  "kind",
  "title",
  "axes",
  "legend",
  "anchor",
  "series",
  "pivot",
  "pivotValues",
  "pivotSeries",
  ...Object.keys(CHART_FORMAT_CHECKS),
]);
const AXES_KEYS = new Set([
  "xTitle",
  "yTitle",
  "x2Title",
  "y2Title",
  "multiLevelLabels",
  "x",
  "y",
  "x2",
  "y2",
]);
const AXIS_TITLE_KEYS = ["xTitle", "yTitle", "x2Title", "y2Title"] as const;
const ANCHOR_KEYS = new Set(["row", "col", "offsetX", "offsetY", "width", "height"]);
const PIVOT_SERIES_KEYS = new Set(["items", "value", ...Object.keys(SERIES_FORMAT_CHECKS)]);
const SERIES_KEYS = new Set([
  "name",
  "nameRange",
  "values",
  "categories",
  ...Object.keys(SERIES_FORMAT_CHECKS),
]);

/** The worksheet dimensions a chart is checked against. */
export interface ChartSheetBounds {
  readonly id: SheetId;
  readonly rowCount: number;
  readonly columns: { readonly length: number };
}

function is_chart_kind(value: unknown): value is ChartKind {
  return typeof value === "string" && Object.hasOwn(CHART_KIND_LABELS, value);
}

function is_legend_position(value: unknown): value is NonNullable<ChartDefinition["legend"]> {
  return LEGEND_POSITIONS.has(value);
}

function valid_chart_id(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.length > 0 &&
    value.length <= MAX_CHART_ID_LENGTH &&
    value === value.trim() &&
    !hasControlCharacters(value)
  );
}

function valid_chart_text(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.length <= MAX_CHART_TEXT_LENGTH &&
    !value.includes(NUL_CHARACTER)
  );
}

function pixels(value: unknown, positive: boolean): value is number {
  return (
    typeof value === "number" &&
    Number.isFinite(value) &&
    (positive ? value > 0 : value >= 0) &&
    value <= MAX_CHART_PIXELS
  );
}

function sanitize_chart_range(value: unknown): ChartRange | null {
  return value === "#REF!" ? value : sanitizeRange(value);
}

/** Whether a series source holds its points itself rather than naming cells. */
export function isChartLiteral(source: ChartSource | undefined): source is ChartLiteral {
  return Array.isArray(source);
}

/** A copy of a range source or of literal points: finite numbers, chart text or null, at most `MAX_CHART_POINTS`. */
function sanitize_chart_source(value: unknown): ChartSource | null {
  if (!Array.isArray(value)) return sanitize_chart_range(value);
  if (value.length > MAX_CHART_POINTS) return null;

  const points: (number | string | null)[] = [];
  for (const point of value as unknown[]) {
    const valid =
      point === null ||
      (typeof point === "number" && Number.isFinite(point)) ||
      valid_chart_text(point);
    if (!valid) return null;
    points.push(point);
  }
  return points;
}

/** A copy of a valid chart, slicer or timeline anchor; null for anything else. */
export function sanitizeChartAnchor(value: unknown): ChartAnchor | null {
  const anchor = dataProperties(value, ANCHOR_KEYS);
  if (
    !anchor ||
    typeof anchor.row !== "number" ||
    !Number.isSafeInteger(anchor.row) ||
    anchor.row < 0 ||
    typeof anchor.col !== "number" ||
    !Number.isSafeInteger(anchor.col) ||
    anchor.col < 0 ||
    !pixels(anchor.offsetX, false) ||
    !pixels(anchor.offsetY, false) ||
    !pixels(anchor.width, true) ||
    !pixels(anchor.height, true)
  ) {
    return null;
  }

  return {
    row: anchor.row,
    col: anchor.col,
    offsetX: anchor.offsetX,
    offsetY: anchor.offsetY,
    width: anchor.width,
    height: anchor.height,
  };
}

function sanitize_series(value: unknown): ChartSeries | null {
  const series = dataProperties(value, SERIES_KEYS);
  if (!series) return null;

  const values = sanitize_chart_source(series.values);
  const name_range =
    series.nameRange === undefined ? undefined : sanitize_chart_range(series.nameRange);
  const categories =
    series.categories === undefined ? undefined : sanitize_chart_source(series.categories);
  if (
    !values ||
    name_range === null ||
    categories === null ||
    (series.name !== undefined && !valid_chart_text(series.name))
  ) {
    return null;
  }

  const copy: ChartSeries = {
    ...(series.name !== undefined ? { name: series.name } : {}),
    ...(name_range !== undefined ? { nameRange: name_range } : {}),
    values,
    ...(categories !== undefined ? { categories } : {}),
  };
  return copy_fields(series, SERIES_FORMAT_CHECKS, copy) ? copy : null;
}

function sanitize_axes(value: unknown): ChartDefinition["axes"] | null {
  const axes = dataProperties(value, AXES_KEYS);
  if (
    !axes ||
    AXIS_TITLE_KEYS.some((key) => axes[key] !== undefined && !valid_chart_text(axes[key])) ||
    (axes.multiLevelLabels !== undefined && typeof axes.multiLevelLabels !== "boolean")
  ) {
    return null;
  }

  const copy: NonNullable<ChartDefinition["axes"]> = {
    ...(axes.multiLevelLabels !== undefined ? { multiLevelLabels: axes.multiLevelLabels } : {}),
  };
  for (const key of AXIS_TITLE_KEYS) {
    const title = axes[key];
    if (typeof title === "string") copy[key] = title;
  }
  return copy_fields(axes, { x: axis, y: axis, x2: axis, y2: axis }, copy) ? copy : null;
}

/**
 * A copy of the value-field positions a chart over a pivot plots: one to
 * `MAX_CHART_SERIES` distinct whole numbers below `MAX_CHART_SERIES`, or
 * null when `value` is not one.
 */
function sanitize_pivot_values(value: unknown): number[] | null {
  if (!Array.isArray(value) || value.length === 0 || value.length > MAX_CHART_SERIES) return null;
  const positions: number[] = [];
  for (const position of value) {
    if (
      !Number.isInteger(position) ||
      position < 0 ||
      position >= MAX_CHART_SERIES ||
      positions.includes(position)
    ) {
      return null;
    }
    positions.push(position);
  }
  return positions;
}

function is_pivot_item(value: unknown): value is CellScalar {
  return (
    value === null ||
    typeof value === "string" ||
    typeof value === "boolean" ||
    (typeof value === "number" && Number.isFinite(value))
  );
}

/** A copy of `ChartDefinition.pivotSeries`, each series at most once; null when `value` is not one. */
function sanitize_pivot_series(value: unknown): ChartPivotSeries[] | null {
  if (!Array.isArray(value) || value.length > MAX_PIVOT_SERIES_FORMATS) return null;

  const formats: ChartPivotSeries[] = [];
  const keys = new Set<string>();
  for (const entry of value as unknown[]) {
    const format = dataProperties(entry, PIVOT_SERIES_KEYS);
    if (!format) return null;

    const { items, value: position } = format;
    if (typeof position !== "number" || !Number.isInteger(position)) return null;
    if (position < 0 || position >= MAX_CHART_SERIES) return null;
    if (items !== undefined) {
      if (!Array.isArray(items) || items.length > MAX_PIVOT_SERIES_ITEMS) return null;
      if (!items.every(is_pivot_item)) return null;
    }

    const key = JSON.stringify([position, items ?? []]);
    if (keys.has(key)) return null;
    keys.add(key);

    const copy: ChartPivotSeries = {
      ...(items === undefined ? {} : { items: [...items] }),
      value: position,
    };
    if (!copy_fields(format, SERIES_FORMAT_CHECKS, copy)) return null;
    formats.push(copy);
  }

  return formats;
}

/**
 * Validate one untrusted chart definition and return an independent plain copy,
 * or null when any field is missing, unknown, mistyped, or above its bound.
 * Range-to-workbook bounds are checked separately by `chartFitsSheets`.
 */
export function sanitizeChartDefinition(value: unknown): ChartDefinition | null {
  try {
    const chart = dataProperties(value, CHART_KEYS);
    if (
      !chart ||
      !valid_chart_id(chart.id) ||
      !is_chart_kind(chart.kind) ||
      (chart.title !== undefined && !valid_chart_text(chart.title)) ||
      (chart.legend !== undefined && !is_legend_position(chart.legend)) ||
      (chart.pivot !== undefined && !valid_chart_text(chart.pivot)) ||
      !Array.isArray(chart.series) ||
      chart.series.length > MAX_CHART_SERIES
    ) {
      return null;
    }

    const anchor = sanitizeChartAnchor(chart.anchor);
    const axes = chart.axes === undefined ? undefined : sanitize_axes(chart.axes);
    // Value positions only mean something for a chart over a pivot.
    const pivot_values =
      chart.pivotValues === undefined || chart.pivot === undefined
        ? undefined
        : sanitize_pivot_values(chart.pivotValues);
    const pivot_series =
      chart.pivotSeries === undefined || chart.pivot === undefined
        ? undefined
        : sanitize_pivot_series(chart.pivotSeries);
    if (!anchor || axes === null || pivot_values === null || pivot_series === null) return null;
    if (chart.pivotValues !== undefined && chart.pivot === undefined) return null;
    if (chart.pivotSeries !== undefined && chart.pivot === undefined) return null;

    const series: ChartSeries[] = [];
    for (const entry of chart.series) {
      const sanitized = sanitize_series(entry);
      if (!sanitized) return null;
      series.push(sanitized);
    }

    const copy: ChartDefinition = {
      id: chart.id,
      kind: chart.kind,
      ...(chart.title !== undefined ? { title: chart.title } : {}),
      ...(axes !== undefined ? { axes } : {}),
      ...(chart.legend !== undefined ? { legend: chart.legend } : {}),
      ...(chart.pivot !== undefined ? { pivot: chart.pivot } : {}),
      ...(pivot_values !== undefined ? { pivotValues: pivot_values } : {}),
      ...(pivot_series !== undefined ? { pivotSeries: pivot_series } : {}),
      anchor,
      series,
    };
    return copy_fields(chart, CHART_FORMAT_CHECKS, copy) ? copy : null;
  } catch {
    // Hostile series arrays, including proxies and custom iterators, can throw during iteration.
    return null;
  }
}

/** Clone one validated chart into an independent plain-data value. */
export function cloneChartDefinition(chart: ChartDefinition): ChartDefinition {
  const cloned = sanitizeChartDefinition(chart);
  if (!cloned) throw new TypeError("Invalid ChartDefinition");
  return cloned;
}

/** Every live source rectangle of a chart; `#REF!` and literal sources are skipped. */
export function chartSourceRanges(chart: ChartDefinition): Range[] {
  const ranges: Range[] = [];
  const add = (range: ChartSource | undefined): void => {
    if (range !== undefined && range !== "#REF!" && !isChartLiteral(range)) ranges.push(range);
  };
  for (const series of chart.series) {
    add(series.nameRange);
    add(series.values);
    add(series.categories);
  }
  return ranges;
}

/** Whether a chart sits inside its owner and every live source lies inside an existing sheet. */
export function chartFitsSheets(
  chart: ChartDefinition,
  owner: ChartSheetBounds,
  sheets: readonly ChartSheetBounds[],
): boolean {
  // A sheet emptied by row deletion keeps its charts pinned at the origin.
  if (
    chart.anchor.row >= Math.max(1, owner.rowCount) ||
    chart.anchor.col >= Math.max(1, owner.columns.length)
  ) {
    return false;
  }

  return chartSourceRanges(chart).every((range) => {
    const sheet = sheets.find((candidate) => candidate.id === range.sheet);
    return (
      sheet !== undefined &&
      Math.max(range.start.row, range.end.row) < sheet.rowCount &&
      Math.max(range.start.col, range.end.col) < sheet.columns.length
    );
  });
}

/** Whether already-sanitized sheet charts are uniquely identified, within limits, and in bounds. */
export function sheetChartsFit(
  charts: readonly ChartDefinition[],
  owner: ChartSheetBounds,
  sheets: readonly ChartSheetBounds[],
): boolean {
  if (charts.length > MAX_CHARTS_PER_SHEET) return false;

  const ids = new Set<string>();
  for (const chart of charts) {
    if (ids.has(chart.id) || !chartFitsSheets(chart, owner, sheets)) return false;
    ids.add(chart.id);
  }
  return true;
}

/** Whether one sheet's untrusted charts are valid, uniquely identified, within limits, and in bounds. */
export function validSheetCharts(
  charts: readonly ChartDefinition[],
  owner: ChartSheetBounds,
  sheets: readonly ChartSheetBounds[],
): boolean {
  if (charts.length > MAX_CHARTS_PER_SHEET) return false;

  const sanitized: ChartDefinition[] = [];
  for (const chart of charts) {
    const copy = sanitizeChartDefinition(chart);
    if (!copy) return false;
    sanitized.push(copy);
  }
  return sheetChartsFit(sanitized, owner, sheets);
}

/** Reject a live workbook whose charts are invalid before a store adopts it. */
export function assertWorkbookCharts(
  sheets: readonly (ChartSheetBounds & { readonly charts?: readonly ChartDefinition[] })[],
): void {
  for (const sheet of sheets) {
    const charts = sheet.charts;
    if (!charts) continue;

    if (!validSheetCharts(charts, sheet, sheets)) {
      throw new SheetwriteError(
        "invalid-snapshot",
        "snapshot-allocate",
        errorMessage("sheet-chart-invalid", `Sheetwrite: invalid chart on sheet ${sheet.id}`),
        { context: { sheet: sheet.id } },
      );
    }
  }
}

/** Whether a chart is anchored on, or reads from, a sheet. */
export function chartTouchesSheet(chart: ChartDefinition, owner: SheetId, sheet: SheetId): boolean {
  return owner === sheet || chartSourceRanges(chart).some((range) => range.sheet === sheet);
}

/** Apply `map` to every live source; literal points stay. Unchanged charts keep their identity. */
export function mapChartSources(
  chart: ChartDefinition,
  map: (range: Range) => ChartRange,
): ChartDefinition {
  let changed = false;
  const map_range = <Source extends ChartSource>(range: Source): Source | ChartRange => {
    if (range === "#REF!" || isChartLiteral(range)) return range;
    const next = map(range);
    if (next !== range) changed = true;
    return next;
  };

  const series = chart.series.map((entry) => {
    const next: ChartSeries = { ...entry, values: map_range(entry.values) };
    if (entry.nameRange !== undefined) next.nameRange = map_range(entry.nameRange);
    if (entry.categories !== undefined) next.categories = map_range(entry.categories);
    return next;
  });
  return changed ? { ...chart, series } : chart;
}

/**
 * One row or column edit on one sheet. `remaining` is the axis length after a
 * delete; a chart whose anchor cell was deleted pins to the first surviving
 * index at the deletion position.
 */
export type ChartAxisEdit =
  | {
      readonly kind: "insert";
      readonly sheet: SheetId;
      readonly axis: "row" | "column";
      readonly at: number;
      readonly count: number;
    }
  | {
      readonly kind: "delete";
      readonly sheet: SheetId;
      readonly axis: "row" | "column";
      readonly at: number;
      readonly count: number;
      readonly remaining: number;
    }
  | {
      readonly kind: "move";
      readonly sheet: SheetId;
      readonly axis: "row" | "column";
      readonly from: number;
      readonly count: number;
      readonly to: number;
    };

/**
 * The new inclusive span of `[start, end]`, or null when every index was deleted.
 * Insert and delete are O(1) from the edit; only moves walk the endpoints.
 */
function rebase_span(start: number, end: number, edit: ChartAxisEdit): [number, number] | null {
  const low = Math.min(start, end);
  const high = Math.max(start, end);
  if (edit.kind === "insert") {
    return [low >= edit.at ? low + edit.count : low, high >= edit.at ? high + edit.count : high];
  }

  if (edit.kind === "delete") {
    const after = edit.at + edit.count;
    if (low >= edit.at && high < after) return null;

    // A deleted endpoint clamps to the nearest surviving index inside the span.
    const next_low = low < edit.at ? low : low < after ? edit.at : low - edit.count;
    const next_high = high < edit.at ? high : high < after ? edit.at - 1 : high - edit.count;
    return [next_low, next_high];
  }

  return remapSpan(low, high, (index) => moveIndex(index, edit.from, edit.count, edit.to));
}

/**
 * `anchor` after one row or column edit of its own sheet: an anchor cell
 * that was deleted pins to the first surviving index at the deletion
 * position. An unchanged anchor keeps its identity.
 */
export function rebaseChartAnchor(anchor: ChartAnchor, edit: ChartAxisEdit): ChartAnchor {
  const rows = edit.axis === "row";
  const index = rows ? anchor.row : anchor.col;
  let mapped: number;
  if (edit.kind === "insert") mapped = index >= edit.at ? index + edit.count : index;
  else if (edit.kind === "move") mapped = moveIndex(index, edit.from, edit.count, edit.to);
  else if (index < edit.at) mapped = index;
  else if (index >= edit.at + edit.count) mapped = index - edit.count;
  else mapped = Math.max(0, Math.min(edit.at, edit.remaining - 1));
  if (mapped === index) return anchor;
  return rows ? { ...anchor, row: mapped } : { ...anchor, col: mapped };
}

/**
 * Rewrite a chart owned by `owner` after one row or column edit. Fully deleted
 * sources become `#REF!`; unchanged charts keep their identity.
 */
export function rebaseChartAxis(
  chart: ChartDefinition,
  owner: SheetId,
  edit: ChartAxisEdit,
): ChartDefinition {
  if (!chartTouchesSheet(chart, owner, edit.sheet)) return chart;

  const rows = edit.axis === "row";
  const rebased = mapChartSources(chart, (range) => {
    if (range.sheet !== edit.sheet) return range;

    const start = rows ? range.start.row : range.start.col;
    const end = rows ? range.end.row : range.end.col;
    const span = rebase_span(start, end, edit);
    if (!span) return "#REF!";
    if (span[0] === Math.min(start, end) && span[1] === Math.max(start, end)) return range;

    return rows
      ? {
          sheet: range.sheet,
          start: { row: span[0], col: range.start.col },
          end: { row: span[1], col: range.end.col },
        }
      : {
          sheet: range.sheet,
          start: { row: range.start.row, col: span[0] },
          end: { row: range.end.row, col: span[1] },
        };
  });
  if (owner !== edit.sheet) return rebased;

  const anchor = rebaseChartAnchor(chart.anchor, edit);
  return anchor === chart.anchor ? rebased : { ...rebased, anchor };
}

/** Rewrite every source on a removed sheet to `#REF!`. */
export function invalidateChartSheet(chart: ChartDefinition, removed: SheetId): ChartDefinition {
  return mapChartSources(chart, (range) => (range.sheet === removed ? "#REF!" : range));
}
