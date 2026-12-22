import type {
  ChartAnchor,
  ChartAxis,
  ChartDefinition,
  ChartKind,
  ChartLine,
  ChartLiteral,
  ChartPivotSeries,
  ChartRange,
  ChartSeries,
  ChartSource,
  DocumentValidationResult,
  SheetSnapshot,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import {
  CHART_AUTOMATIC_GAP_WIDTH,
  CHART_AUTOMATIC_HOLE_SIZE,
  CHART_AUTOMATIC_LEGEND,
  CHART_AUTOMATIC_OVERLAP,
  CHART_AUTOMATIC_STACKED_GAP_WIDTH,
  CHART_AUTOMATIC_STACKED_OVERLAP,
  CHART_AUTOMATIC_TEXT_POINTS,
  CHART_AUTOMATIC_TITLE_POINTS,
  isChartLiteral,
  labelToCol,
  MAX_CHART_POINTS,
  sheetNameKey,
} from "@sheetwrite/core/codec";

import {
  CHART_COLORS_CONTENT,
  chartAreaOf,
  CHART_COLORS_REL,
  CHART_STYLE_CONTENT,
  CHART_STYLE_REL,
  readAxis,
  readChartColors,
  readChartLabels,
  readDataTable,
  readLegend,
  drawnLine,
  drawnMarker,
  readSeriesFormat,
  readShape,
  readText,
} from "./chart-format-xml.js";
import { CHART_NAMESPACES } from "./chart-xml.js";
import { MAX_COLUMNS, MAX_ROWS, readDrawingAnchor } from "./drawing-anchor.js";
import type { DrawingReader, DrawingReadInput } from "./drawing-read.js";
import type { OpcPackage } from "./opc.js";
import { type ChartedPivot, chartedPivot } from "./pivot-chart-source.js";
import { validateCodecSnapshot, type XlsxCodecContext } from "./resources.js";
import {
  decodeXstring,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlLocalName,
  xmlRootMatches,
} from "./xml.js";

const A1_RANGE =
  /^(?:'((?:[^']|'')+)'|([^'!]+))!\$?([A-Z]{1,3})\$?([1-9]\d*)(?::\$?([A-Z]{1,3})\$?([1-9]\d*))?$/i;
/** `c:grouping` values and the model's `grouping` for each; Clustered and Standard have none. */
const GROUPINGS: Readonly<Record<string, ChartDefinition["grouping"] | null>> = {
  standard: null,
  clustered: null,
  stacked: "stacked",
  percentStacked: "percentStacked",
};
/** `c14:style` names `c:style` plus this. */
const LEGACY_STYLE_OFFSET = 100;
/** ECMA-376's `c:style` runs from 1 to 48. */
const MAX_LEGACY_STYLE = 48;

/** A graphic frame of a worksheet drawing that shows chart part `part`. */
interface ChartFrame {
  readonly anchor: XmlElement;
  readonly part: string;
  readonly sheet: SheetSnapshot;
  readonly sheetNumber: number;
  /** The charts read for the sheet so far. */
  readonly charts: readonly ChartDefinition[];
  /** The sidecar's charts of the sheet by ID that no frame has matched yet. */
  readonly authored: ReadonlyMap<string, ChartDefinition>;
}

function value_of(element: XmlElement | undefined, name: string): string | undefined {
  const node = element && xmlChild(element, name);
  return node && xmlAttribute(node, "val");
}

function descendants(element: XmlElement, name: string): XmlElement[] {
  return element.children.flatMap((node) =>
    xmlLocalName(node.name) === name ? [node] : descendants(node, name),
  );
}

/** Rich text joins its runs; a literal `c:v` holds plain series text. */
function chart_text(element: XmlElement | undefined): string | undefined {
  if (!element) return undefined;

  const runs = descendants(element, "t");
  const text =
    runs.length > 0 ? runs.map((run) => run.text).join("") : descendants(element, "v")[0]?.text;
  return text === undefined ? undefined : decodeXstring(text);
}

/** The gap width Excel 16.0.20625 draws for a bar chart without `c:gapWidth`. */
const ABSENT_GAP_WIDTH = 150;
/** Excel's Doughnut Hole Size runs from 1 to 90%. */
const MAX_HOLE_SIZE = 90;

/** The text Excel shows in an axis title that has no text of its own. */
const AXIS_TITLE_TEXT = "Axis Title";
/** The text Excel shows in a chart title of a chart with several series that has no text of its own. */
const CHART_TITLE_TEXT = "Chart Title";

/**
 * The text of a `c:title`, or `automatic` when it has none: Excel draws a
 * title without text as its automatic title.
 */
function title_text(title: XmlElement | undefined, automatic: string): string | undefined {
  if (!title) return undefined;
  return chart_text(xmlChild(title, "tx")) ?? automatic;
}

/**
 * The chart title Excel 16.0.20625 draws: the title's text, else its automatic
 * title, which is the first series's name on a pie chart or a chart with one
 * series, and "Chart Title" otherwise. Without a `c:title`, a chart with one
 * series still shows its automatic title unless `c:autoTitleDeleted` is on.
 */
function chart_title(
  chart: XmlElement,
  plots: readonly XmlElement[],
  kind: ChartKind,
): string | undefined {
  // A combo chart's series are in several plots.
  const series = plots.flatMap((plot) => xmlChildren(plot, "ser"));
  const named = kind === "pie" || series.length === 1;
  const series_name = chart_text(series[0] && xmlChild(series[0], "tx"));
  const automatic = named && series_name !== undefined ? series_name : CHART_TITLE_TEXT;
  const title = xmlChild(chart, "title");
  if (title) return title_text(title, automatic);
  const deleted = xmlChild(chart, "autoTitleDeleted");
  const shown =
    deleted !== undefined && ["0", "false"].includes(xmlAttribute(deleted, "val") ?? "1");
  return shown && series.length === 1 && series_name !== undefined ? series_name : undefined;
}

function parse_range(formula: string, snapshot: WorkbookSnapshot): ChartRange | undefined {
  if (formula === "#REF!") return formula;

  const match = A1_RANGE.exec(formula.trim());
  if (!match) return undefined;

  const name = match[1]?.replaceAll("''", "'") ?? match[2] ?? "";
  const sheet = snapshot.sheets.find(
    (candidate) => sheetNameKey(candidate.name) === sheetNameKey(name),
  );
  const start_column = match[3];
  const start_row = match[4];
  if (!sheet || start_column === undefined || start_row === undefined) return undefined;

  // The pattern is case-insensitive, but column labels convert from upper case only.
  const first_column = start_column.toUpperCase();
  const last_column = (match[5] ?? start_column).toUpperCase();
  const start = { row: Number(start_row) - 1, col: labelToCol(first_column) };
  const end = { row: Number(match[6] ?? start_row) - 1, col: labelToCol(last_column) };
  if (end.row < start.row || end.col < start.col || end.row >= MAX_ROWS || end.col >= MAX_COLUMNS) {
    return undefined;
  }
  return { sheet: sheet.id, start, end };
}

/**
 * A cell-range source of `c:tx`, `c:cat`, `c:val`, `c:xVal` or `c:yVal`.
 * `null` means the source exists but is not one range (literal points, unions,
 * names).
 */
function source_range(
  element: XmlElement | undefined,
  snapshot: WorkbookSnapshot,
): ChartRange | null | undefined {
  if (!element) return undefined;

  const formula = descendants(element, "f")[0]?.text;
  if (formula === undefined) return null;
  return parse_range(formula, snapshot) ?? null;
}

/**
 * The points of a `c:numLit` or `c:strLit`, as Excel saves a series whose
 * values or categories are an array constant such as `={1,2,3}`. Indices
 * without a `c:pt` are gaps. `null` when the list holds more points than a
 * series can, or when it is not a literal.
 */
function literal_points(element: XmlElement | undefined): ChartLiteral | null {
  const numeric = element && xmlChild(element, "numLit");
  const literal = numeric ?? (element && xmlChild(element, "strLit"));
  if (!literal) return null;

  const count = Number(value_of(literal, "ptCount") ?? 0);
  if (!Number.isSafeInteger(count) || count < 0 || count > MAX_CHART_POINTS) return null;
  const points = new Array<number | string | null>(count).fill(null);
  for (const point of xmlChildren(literal, "pt")) {
    const index = Number(xmlAttribute(point, "idx"));
    const text = xmlChild(point, "v")?.text;
    if (!Number.isSafeInteger(index) || index < 0 || index >= count || text === undefined) continue;
    const value = numeric ? Number(text) : text;
    // A number literal that does not parse is a gap, as a text cell is in a value range.
    points[index] = typeof value === "number" && !Number.isFinite(value) ? null : value;
  }
  return points;
}

/**
 * A source of `c:cat`, `c:val`, `c:xVal` or `c:yVal`: a cell range, or the
 * literal points of a series that has no cells behind them. `null` means a
 * source the model cannot hold (unions, names).
 */
function series_source(
  element: XmlElement | undefined,
  snapshot: WorkbookSnapshot,
): ChartSource | null | undefined {
  return literal_points(element) ?? source_range(element, snapshot);
}

/** Sheetwrite writes a missing scatter X source as the literal positions 1..n. */
function is_position_literal(element: XmlElement | undefined): boolean {
  const literal = element && xmlChild(element, "numLit");
  if (!literal) return false;

  return xmlChildren(literal, "pt").every(
    (point, index) =>
      xmlAttribute(point, "idx") === String(index) &&
      xmlChild(point, "v")?.text === String(index + 1),
  );
}

function read_series(
  entry: XmlElement,
  index: number,
  chart: Pick<ChartDefinition, "kind" | "colors" | "dataLabels" | "radarFilled">,
  snapshot: WorkbookSnapshot,
): ChartSeries | undefined {
  const scatter = chart.kind === "scatter";
  const values = series_source(xmlChild(entry, scatter ? "yVal" : "val"), snapshot);
  const categories_node = xmlChild(entry, scatter ? "xVal" : "cat");
  const categories =
    scatter && is_position_literal(categories_node)
      ? undefined
      : series_source(categories_node, snapshot);
  const tx = xmlChild(entry, "tx");
  const name_range = tx && xmlChild(tx, "strRef") ? source_range(tx, snapshot) : undefined;
  const name = name_range === undefined ? chart_text(tx) : undefined;
  if (!values || categories === null || name_range === null) return undefined;

  return {
    values,
    ...(categories === undefined ? {} : { categories }),
    ...(name_range === undefined ? {} : { nameRange: name_range }),
    ...(name === undefined ? {} : { name }),
    ...readSeriesFormat(entry, chart, index),
  };
}

function chart_kind(plot: XmlElement): ChartKind | undefined {
  const grouping = value_of(plot, "grouping");
  if (grouping !== undefined && !Object.hasOwn(GROUPINGS, grouping)) return undefined;

  switch (xmlLocalName(plot.name)) {
    case "barChart":
      return value_of(plot, "barDir") === "bar" ? "bar" : "column";
    case "lineChart":
      return "line";
    case "areaChart":
      return "area";
    case "pieChart":
      return "pie";
    case "doughnutChart":
      return "doughnut";
    case "scatterChart":
      return "scatter";
    case "radarChart":
      return "radar";
    default:
      return undefined;
  }
}

/**
 * Axis titles and formats by axis role, and Excel's Multi-level Category
 * Labels setting of the category axis. The plot lists the category (or
 * scatter X) axis first. A bar chart draws that axis on the left, where the
 * renderer draws `yTitle` and `y`. Producers disagree on `c:axPos` for bar
 * charts, so it is not read. Axis labels at `points`, the chart's text
 * size, have no size of their own.
 */
function read_axes(
  plot_area: XmlElement,
  plot: XmlElement,
  kind: ChartKind,
  points: number,
): ChartDefinition["axes"] {
  const [category_axis, value_axis] = plot_axes(plot_area, plot);
  const format_of = (axis: XmlElement | undefined, value: boolean) =>
    axis_format(axis, value, points);
  const category: { title: string | undefined; format: ChartAxis | undefined } = {
    title: title_text(category_axis && xmlChild(category_axis, "title"), AXIS_TITLE_TEXT),
    format: format_of(category_axis, false),
  };
  const value = {
    title: title_text(value_axis && xmlChild(value_axis, "title"), AXIS_TITLE_TEXT),
    format: format_of(value_axis, true),
  };
  // Axis position: the value axis's `crossBetween` tells whether the category
  // points sit on the tick marks; kept where it differs from the kind's default.
  const on_ticks = value_of(value_axis, "crossBetween") === "midCat";
  if ((kind === "line" || kind === "area") && on_ticks !== (kind === "area")) {
    category.format = { ...category.format, onTickMarks: on_ticks };
  }
  const [x, y] = kind === "bar" ? [value, category] : [category, value];
  // A CT_Boolean without `val` is true.
  const flat = category_axis && xmlChild(category_axis, "noMultiLvlLbl");
  const flat_labels =
    flat !== undefined && ["1", "true", undefined].includes(xmlAttribute(flat, "val"));
  const axes = {
    ...(x.title === undefined ? {} : { xTitle: x.title }),
    ...(y.title === undefined ? {} : { yTitle: y.title }),
    ...(flat_labels ? { multiLevelLabels: false } : {}),
    ...(x.format === undefined ? {} : { x: x.format }),
    ...(y.format === undefined ? {} : { y: y.format }),
  };
  return Object.keys(axes).length === 0 ? undefined : axes;
}

/** The category and value axes a plot's `c:axId` pair names. */
function plot_axes(
  plot_area: XmlElement,
  plot: XmlElement,
): [XmlElement | undefined, XmlElement | undefined] {
  const axis_of = (axis_id: XmlElement | undefined) => {
    const id = axis_id && xmlAttribute(axis_id, "val");
    return plot_area.children.find(
      (entry) =>
        ["catAx", "dateAx", "valAx"].includes(xmlLocalName(entry.name)) &&
        value_of(entry, "axId") === id,
    );
  };
  const [first, second] = xmlChildren(plot, "axId");
  return [axis_of(first), axis_of(second)];
}

/** An axis's Format Axis options and font; labels at `points`, the chart's text size, have no size of their own. */
function axis_format(
  axis: XmlElement | undefined,
  value: boolean,
  points: number,
): ChartAxis | undefined {
  const format = readAxis(axis, value);
  const text = readText(axis && xmlChild(axis, "txPr"), points);
  return text ? { ...format, text } : format;
}

/**
 * A combo chart's secondary axes, which `plot` reads: the value axis, whose
 * gridlines are off unless the file has them, and the category axis, kept
 * only when it is drawn, as Excel deletes it by default.
 */
function read_secondary_axes(
  plot_area: XmlElement,
  plot: XmlElement,
  points: number,
): Pick<NonNullable<ChartDefinition["axes"]>, "x2" | "y2" | "x2Title" | "y2Title"> {
  const [category_axis, value_axis] = plot_axes(plot_area, plot);
  const value_title = title_text(value_axis && xmlChild(value_axis, "title"), AXIS_TITLE_TEXT);
  const category_title = title_text(
    category_axis && xmlChild(category_axis, "title"),
    AXIS_TITLE_TEXT,
  );
  const value = axis_format(value_axis, false, points);
  const { hidden, ...shown } = axis_format(category_axis, false, points) ?? {};
  const drawn = category_axis !== undefined && hidden !== true;
  return {
    ...(value === undefined ? {} : { y2: value }),
    ...(drawn ? { x2: { ...shown, hidden: false } } : {}),
    ...(value_title === undefined ? {} : { y2Title: value_title }),
    ...(drawn && category_title !== undefined ? { x2Title: category_title } : {}),
  };
}

/** What a chart over a pivot takes from it instead of its own series. */
type PivotLink = Pick<ChartDefinition, "pivot" | "pivotValues" | "pivotSeries">;

/** The pivot that the PivotChart `root` names in its `c:pivotSource`. */
function charted_pivot(
  root: XmlElement,
  pivots: readonly ChartedPivot[],
): ChartedPivot | undefined {
  const source = xmlChild(root, "pivotSource");
  const name = source && xmlChild(source, "name")?.text;
  return name === undefined ? undefined : chartedPivot(name, pivots);
}

/**
 * The chart before model validation, or undefined when its DrawingML has no
 * model equivalent. A chart over a pivot holds the pivot's values, so it keeps
 * no series and reads the pivot again. Its pivot comes from `authored`, the
 * chart as Sheetwrite wrote it, or from `charted`, the pivot that a PivotChart
 * made in Excel names; the series formats then become `pivotSeries`. Other
 * PivotCharts stay preserved.
 */
function read_definition(
  root: XmlElement,
  anchor: ChartAnchor,
  id: string,
  snapshot: WorkbookSnapshot,
  authored: PivotLink | undefined,
  charted: ChartedPivot | undefined,
  styles: Pick<ChartDefinition, "colors" | "style">,
): ChartDefinition | undefined {
  const chart = xmlChild(root, "chart");
  const plot_area = chart && xmlChild(chart, "plotArea");
  const is_authored = authored?.pivot !== undefined;
  const pivot = is_authored ? authored.pivot : charted?.pivot.id;
  const pivot_chart = xmlChild(root, "pivotSource") !== undefined;
  if (!chart || !plot_area || (pivot_chart && pivot === undefined)) return undefined;

  // A combo chart holds several plots of columns, lines and areas, each on
  // the primary axes or on the secondary ones. Excel saves them areas first,
  // then columns, then lines, whatever their axis, and saves the primary axes
  // first. The first plot on the primary axes gives the chart's kind and
  // Stacked type, and each series of another plot keeps its own.
  const plots = plot_area.children.filter((node) => xmlLocalName(node.name).endsWith("Chart"));
  const kinds = plots.map(chart_kind);
  const combo = plots.length > 1;
  if (
    combo &&
    !kinds.every((entry) => entry === "column" || entry === "line" || entry === "area")
  ) {
    return undefined;
  }
  const primary_axis = plot_area.children.find((node) => xmlLocalName(node.name) === "valAx");
  const primary_id = primary_axis && value_of(primary_axis, "axId");
  const on_secondary = plots.map((entry) => {
    const value_axis = xmlChildren(entry, "axId")[1];
    return combo && (value_axis && xmlAttribute(value_axis, "val")) !== primary_id;
  });
  const main = Math.max(0, on_secondary.indexOf(false));
  const plot = plots[main];
  const kind = kinds[main];
  if (!plot || !kind || kinds.includes(undefined)) return undefined;
  const secondary_plot = plots.find((_, index) => on_secondary[index]);

  const data_labels = readChartLabels(plot);
  const legacy_style = read_legacy_style(root);
  // Stacked and 100% Stacked; a scatter, pie or doughnut has none.
  const grouping = GROUPINGS[value_of(plot, "grouping") ?? "standard"] ?? null;
  const stacked = grouping !== null && kind !== "scatter" && kind !== "pie" && kind !== "doughnut";
  // Gap Width and Series Overlap of a column or bar chart, where they differ from Excel's default.
  // Without the elements, Excel draws a gap width of 150 and no overlap.
  const bar_plot = plots.find((entry) => xmlLocalName(entry.name) === "barChart") ?? plot;
  const gap_width = Number(value_of(bar_plot, "gapWidth") ?? ABSENT_GAP_WIDTH);
  const overlap = Number(value_of(bar_plot, "overlap") ?? 0);
  const bars = {
    ...(Number.isInteger(gap_width) &&
    gap_width >= 0 &&
    gap_width <= 500 &&
    gap_width !== (stacked ? CHART_AUTOMATIC_STACKED_GAP_WIDTH : CHART_AUTOMATIC_GAP_WIDTH)
      ? { gapWidth: gap_width }
      : {}),
    ...(Number.isInteger(overlap) &&
    Math.abs(overlap) <= 100 &&
    overlap !== (stacked ? CHART_AUTOMATIC_STACKED_OVERLAP : CHART_AUTOMATIC_OVERLAP)
      ? { overlap }
      : {}),
  };
  // Doughnut Hole Size, where it differs from Excel's 75%.
  const hole_size = Number(value_of(plot, "holeSize") ?? CHART_AUTOMATIC_HOLE_SIZE);
  const doughnut =
    Number.isInteger(hole_size) &&
    hole_size >= 1 &&
    hole_size <= MAX_HOLE_SIZE &&
    hole_size !== CHART_AUTOMATIC_HOLE_SIZE
      ? { holeSize: hole_size }
      : {};
  const format = {
    kind,
    ...styles,
    ...(legacy_style === undefined ? {} : { legacyStyle: legacy_style }),
    ...(data_labels === undefined ? {} : { dataLabels: data_labels }),
    ...(stacked ? { grouping } : {}),
    // Filled Radar; a radar of lines draws each series's markers, or none.
    ...(kind === "radar" && value_of(plot, "radarStyle") === "filled" ? { radarFilled: true } : {}),
  };
  const series: ChartSeries[] = [];
  const pivot_series: ChartPivotSeries[] = [];
  // Series read in their `c:order` across the plots, each with its plot's
  // kind, Stacked type and axis.
  const entries = !is_authored
    ? plots
        .flatMap((entry, index) => {
          const plot_grouping = GROUPINGS[value_of(entry, "grouping") ?? "standard"] ?? null;
          return xmlChildren(entry, "ser").map((ser) => ({
            ser,
            kind: kinds[index] ?? kind,
            grouping: plot_grouping,
            secondary: on_secondary[index] === true,
            order: Number(value_of(ser, "order") ?? Number.NaN),
          }));
        })
        .toSorted((left, right) => left.order - right.order)
    : [];
  for (const [index, entry] of entries.entries()) {
    const own = combo && (entry.kind !== kind || entry.grouping !== grouping);
    const plot_type: Pick<ChartSeries, "kind" | "grouping" | "secondaryAxis"> = {
      ...(own && (entry.kind === "column" || entry.kind === "line" || entry.kind === "area")
        ? { kind: entry.kind, ...(entry.grouping === null ? {} : { grouping: entry.grouping }) }
        : {}),
      ...(entry.secondary ? { secondaryAxis: true } : {}),
    };
    const plot_format = { ...format, kind: entry.kind };

    if (pivot !== undefined) {
      const key = charted?.series[index];
      const own_format = { ...readSeriesFormat(entry.ser, plot_format, index), ...plot_type };
      if (key === undefined || Object.keys(own_format).length === 0) continue;
      const { items, value } = key;
      pivot_series.push({ ...(items.length > 0 ? { items } : {}), value, ...own_format });
      continue;
    }

    const read = read_series(entry.ser, index, plot_format, snapshot);
    if (!read) return undefined;
    series.push({ ...read, ...plot_type });
  }
  const chart_area = chartAreaOf(readShape(xmlChild(root, "spPr")));
  const plot_shape = readShape(xmlChild(plot_area, "spPr"));
  const data_table = readDataTable(xmlChild(plot_area, "dTable"));

  // Each element's font keeps only what differs from the chart's text, which Excel sizes at 9 pt.
  const text = readText(xmlChild(root, "txPr"), CHART_AUTOMATIC_TEXT_POINTS);
  const points = text?.size ?? CHART_AUTOMATIC_TEXT_POINTS;
  const title = chart_title(chart, plots, kind);
  const title_node = xmlChild(chart, "title");
  const title_tx = title_node && xmlChild(title_node, "tx");
  const title_text_font = readText(
    (title_node && xmlChild(title_node, "txPr")) ?? (title_tx && xmlChild(title_tx, "rich")),
    text?.size ?? CHART_AUTOMATIC_TITLE_POINTS,
  );
  const legend_node = xmlChild(chart, "legend");
  const legend_text = readText(legend_node && xmlChild(legend_node, "txPr"), points);
  // Slices are not counted here; only a bar chart's entries are numbered from the end.
  const legend_count =
    kind === "pie" || kind === "doughnut" ? Number.MAX_SAFE_INTEGER : entries.length;
  const primary_axes = read_axes(plot_area, plot, kind, points);
  const secondary_axes = secondary_plot
    ? read_secondary_axes(plot_area, secondary_plot, points)
    : {};
  const axes =
    primary_axes === undefined && Object.keys(secondary_axes).length === 0
      ? undefined
      : { ...primary_axes, ...secondary_axes };
  const legend = legend_node
    ? readLegend(
        legend_node,
        { kind, series, ...(axes ? { axes } : {}), ...(stacked ? { grouping } : {}) },
        legend_count,
      )
    : { legend: "none" as const };
  return {
    id,
    anchor,
    series,
    ...legend,
    ...format,
    ...(kind === "column" || kind === "bar" ? bars : {}),
    ...(kind === "doughnut" ? doughnut : {}),
    ...(title === undefined ? {} : { title }),
    ...(text ? { text } : {}),
    ...(title_text_font ? { titleText: title_text_font } : {}),
    ...(legend_text ? { legendText: legend_text } : {}),
    ...(axes ? { axes } : {}),
    ...(chart_area ? { chartArea: chart_area } : {}),
    ...(plot_shape ? { plotArea: plot_shape } : {}),
    ...(data_table ? { dataTable: data_table } : {}),
    ...(pivot === undefined ? {} : { pivot }),
    ...(is_authored && authored.pivotValues ? { pivotValues: [...authored.pivotValues] } : {}),
    ...(is_authored && authored.pivotSeries ? { pivotSeries: [...authored.pivotSeries] } : {}),
    ...(pivot_series.length > 0 ? { pivotSeries: pivot_series } : {}),
  };
}

/**
 * Validate one candidate against the model, with the charts already read for
 * its sheet so the per-sheet chart limit applies too. Only sheet bounds and
 * charts are checked, so no cell or other metadata is validated again.
 */
function admit_chart(
  candidate: ChartDefinition | undefined,
  sheet: SheetSnapshot,
  imported: readonly ChartDefinition[],
  { snapshot, extendSheet: extend_sheet }: DrawingReadInput,
  context: XlsxCodecContext,
): { chart?: ChartDefinition; atLimit: boolean } {
  if (candidate === undefined) return { atLimit: false };

  const { anchor, series } = candidate;
  extend_sheet(sheet, anchor.row, anchor.col);
  for (const entry of series) {
    for (const reference of [entry.values, entry.categories, entry.nameRange]) {
      if (!reference || reference === "#REF!" || isChartLiteral(reference)) continue;
      const owner = snapshot.sheets.find((target) => target.id === reference.sheet);
      if (owner) extend_sheet(owner, reference.end.row, reference.end.col);
    }
  }

  const candidates = [...imported, candidate];
  const probe = {
    schemaVersion: 1,
    workbook: { activeSheet: sheet.id },
    sheets: snapshot.sheets.map((entry) => ({
      id: entry.id,
      name: entry.name,
      order: entry.order,
      rowCount: entry.rowCount,
      columns: entry.columns,
      cells: [],
      ...(entry === sheet ? { charts: candidates } : {}),
    })),
  };

  // Core keeps the per-sheet chart limit private, so its validation result is
  // the signal. A probe with one more chart reports the array-level
  // resource error when this sheet is full; its repeated ID is irrelevant.
  const is_full = (result: DocumentValidationResult) =>
    !result.ok &&
    result.errors.some(
      (error) => error.code === "resource-limit" && error.path.endsWith(".charts"),
    );
  const checked = validateCodecSnapshot(probe, context);
  if (!checked.ok) return { atLimit: is_full(checked) };

  candidates.push(candidate);
  const chart = checked.value.sheets.find((entry) => entry.id === sheet.id)?.charts?.at(-1);
  return { ...(chart ? { chart } : {}), atLimit: is_full(validateCodecSnapshot(probe, context)) };
}

/** Native anchors may differ from the authored pixels by DrawingML rounding (LibreOffice uses 1/100 mm). */
const ANCHOR_ROUNDING_PIXELS = 0.5;

/** Whether two flat records hold the same fields with the same values. */
function same_fields(left: object | undefined, right: object): boolean {
  if (left === undefined) return false;
  const entries = Object.entries(left);
  return (
    entries.length === Object.keys(right).length &&
    entries.every(([key, value]) => (right as Record<string, unknown>)[key] === value)
  );
}

/**
 * Restore what DrawingML cannot hold from the chart Sheetwrite wrote: its
 * omitted legend default, and its subpixel anchor while the native anchor
 * still matches it. Native content wins everywhere else.
 */
function reconcile_authored(chart: ChartDefinition, authored: ChartDefinition): void {
  // The writer writes a legend without a position at the bottom.
  if (authored.legend === undefined && chart.legend === CHART_AUTOMATIC_LEGEND) {
    delete chart.legend;
  }
  // The writer writes the line and marker a series draws when it has none; both read back as none.
  for (const [index, series] of chart.series.entries()) {
    const source = authored.series[index];
    // The line's written defaults read back as Automatic where the authored line left them so.
    if (source?.line === undefined && same_fields(series.line, drawnLine(chart.kind, undefined))) {
      delete series.line;
    } else if (series.line !== undefined) {
      const line: ChartLine = { ...series.line };
      const drawn = drawnLine(chart.kind, {});
      for (const key of Object.keys(drawn) as (keyof ChartLine)[]) {
        if (source?.line?.[key] === undefined && line[key] === drawn[key]) delete line[key];
      }
      // An empty authored line still means a line on a scatter series.
      if (Object.keys(line).length === 0 && source?.line === undefined) delete series.line;
      else series.line = line;
    }
    const { marker } = series;
    if (source?.marker === undefined && same_fields(marker, drawnMarker(chart.kind, undefined))) {
      delete series.marker;
    }
  }

  const { anchor } = chart;
  const close = (left: number, right: number) => Math.abs(left - right) <= ANCHOR_ROUNDING_PIXELS;
  if (
    anchor.row === authored.anchor.row &&
    anchor.col === authored.anchor.col &&
    close(anchor.offsetX, authored.anchor.offsetX) &&
    close(anchor.offsetY, authored.anchor.offsetY) &&
    close(anchor.width, authored.anchor.width) &&
    close(anchor.height, authored.anchor.height)
  ) {
    chart.anchor = { ...authored.anchor };
  }
}

/**
 * The chart's `c:style`. Excel writes it in markup compatibility as
 * `c14:style`, 100 more, with `c:style` as the fallback; both name one style.
 */
function read_legacy_style(root: XmlElement): number | undefined {
  const alternate = xmlChild(root, "AlternateContent");
  const element =
    xmlChild(root, "style") ?? (alternate ? descendants(alternate, "style")[0] : undefined);
  const value = Number(element && xmlAttribute(element, "val"));
  const style = value > LEGACY_STYLE_OFFSET ? value - LEGACY_STYLE_OFFSET : value;
  return Number.isInteger(style) && style >= 1 && style <= MAX_LEGACY_STYLE ? style : undefined;
}

/** The root of the part of `chart_part` related as `type`, when it has the content type `content`. */
async function related_root(
  package_file: OpcPackage,
  chart_part: string,
  [type, content]: readonly [string, string],
  context: XlsxCodecContext,
): Promise<XmlElement | undefined> {
  const part = package_file
    .relationships(chart_part)
    .find((entry) => !entry.external && entry.type === type)?.target;
  // The content type also tells that the part exists.
  if (part === undefined || package_file.contentType(part) !== content) return undefined;
  return parseXml(await package_file.readBytes(part), part, context);
}

/** The palette of the chart's Chart Colors part and the ID of its Chart Style part. */
async function read_styles(
  package_file: OpcPackage,
  chart_part: string,
  context: XlsxCodecContext,
): Promise<Pick<ChartDefinition, "colors" | "style">> {
  const palette = await related_root(
    package_file,
    chart_part,
    [CHART_COLORS_REL, CHART_COLORS_CONTENT],
    context,
  );
  const style = await related_root(
    package_file,
    chart_part,
    [CHART_STYLE_REL, CHART_STYLE_CONTENT],
    context,
  );
  const colors = palette && readChartColors(palette);
  const id = Number(style && xmlAttribute(style, "id"));
  return {
    ...(colors === undefined ? {} : { colors }),
    ...(Number.isInteger(id) && id >= 0 ? { style: id } : {}),
  };
}

/**
 * The chart of `frame` when the model can hold it, and whether its sheet
 * then holds as many charts as the model allows.
 */
export async function readChartFrame(
  { packageFile: package_file, input, context }: DrawingReader,
  {
    anchor: anchor_node,
    part,
    sheet,
    sheetNumber: sheet_number,
    charts,
    authored: sidecar,
  }: ChartFrame,
): Promise<{ chart?: ChartDefinition; atLimit: boolean }> {
  const anchor = readDrawingAnchor(anchor_node, sheet);
  const chart_root = parseXml(await package_file.readBytes(part), part, context);
  const frame = descendants(anchor_node, "cNvPr")[0];
  const authored = sidecar.get((frame && xmlAttribute(frame, "name")) ?? "");
  const id = authored?.id ?? `xlsx-chart-${sheet_number}-${charts.length + 1}`;
  const candidate =
    anchor && xmlRootMatches(chart_root, "chartSpace", CHART_NAMESPACES)
      ? read_definition(
          chart_root,
          anchor,
          id,
          input.snapshot,
          authored,
          charted_pivot(chart_root, input.pivots),
          await read_styles(package_file, part, context),
        )
      : undefined;
  if (candidate && authored) reconcile_authored(candidate, authored);
  return admit_chart(candidate, sheet, charts, input, context);
}
