import type {
  ChartAxis,
  ChartDefinition,
  ChartRange,
  ChartSeries,
  ChartSeriesView,
  ChartSource,
  ChartText,
  ChartView,
  SheetSnapshot,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import {
  CHART_AUTOMATIC_AXIS_TITLE_POINTS,
  CHART_AUTOMATIC_GAP_WIDTH,
  CHART_AUTOMATIC_HOLE_SIZE,
  CHART_AUTOMATIC_OVERLAP,
  CHART_AUTOMATIC_STACKED_GAP_WIDTH,
  CHART_AUTOMATIC_STACKED_OVERLAP,
  CHART_AUTOMATIC_TEXT_POINTS,
  CHART_AUTOMATIC_TITLE_POINTS,
  chartPlots,
  chartSeriesKind,
  colToA1,
  isChartLiteral,
  numberFormatDateKind,
} from "@sheetwrite/core/codec";

import { locatePoints, type PivotCells, type PointCells } from "./chart-cells.js";
import {
  axisLineXml,
  axisNumberFormatXml,
  CHART_COLORS_CONTENT,
  CHART_COLORS_REL,
  CHART_STYLE_CONTENT,
  CHART_STYLE_REL,
  chartAreaXml,
  chartColorsXml,
  chartStyleXml,
  dataTableXml,
  gridlinesXml,
  labelsXml,
  legendXml,
  scalingXml,
  seriesFormatXml,
  shapeXml,
  textRunXml,
  textXml,
} from "./chart-format-xml.js";
import {
  CHART_CONTENT,
  CHART_NS,
  CHART_REL,
  DRAWING_CONTENT,
  EMU_PER_PIXEL,
  SPREADSHEET_DRAWING_NS,
} from "./chart-xml.js";
import { DRAWINGML_NS, RELATIONSHIPS_NS } from "./format.js";
import { type ContentTypeOverride, relationshipsPart, relationshipsXml } from "./opc.js";
import type { XlsxCodecContext } from "./resources.js";
import { encodeXstring, escapeXml, XmlBuffer } from "./xml.js";
import type { ZipPart } from "./zip.js";

/** Axis ids are local to one chart part; each axis names the other as its crossing axis. */
const CATEGORY_AXIS_ID = 1;
const VALUE_AXIS_ID = 2;
/** The secondary axes of a combo chart: its category axis and its value axis at the right. */
const SECONDARY_CATEGORY_AXIS_ID = 3;
const SECONDARY_VALUE_AXIS_ID = 4;

/**
 * `c:smooth` of a line or scatter series: Smoothed line. It is written either
 * way, because Excel smooths a series without one.
 */
function smooth_xml(chart: ChartDefinition, series: ChartSeries | undefined): string {
  if (chart.kind !== "line" && chart.kind !== "scatter") return "";
  return `<c:smooth val="${series?.smooth ? 1 : 0}"/>`;
}

/**
 * Whether the category axis is a date axis, as Excel saves it: Axis Type ›
 * Date axis, or Automatic over categories that are all dates.
 */
function date_axis(chart: ChartDefinition, view: ChartView | undefined): boolean {
  const axis = chart.kind === "bar" ? chart.axes?.y : chart.axes?.x;
  if (axis?.type !== undefined) return axis.type === "date";
  const source = view?.series.find((entry) => entry.categories.length > 0);
  if (!source || source.categoryLevels.length > 0) return false;
  const format = source.categoryFormats.find((code) => code !== null) ?? undefined;
  return (
    numberFormatDateKind(format) === "date" &&
    source.categories.every((category) => typeof category === "number")
  );
}

/** A part a drawing object refers to: its relationship type and absolute target. */
interface DrawingTarget {
  readonly type: string;
  readonly target: string;
}

/** One object to place in a worksheet drawing: a picture, a chart, or a slicer or timeline shape. */
export interface DrawingObject {
  /** The parts the anchor refers to; a slicer shape names its view, not a part, and has none. */
  readonly targets: readonly DrawingTarget[];
  /**
   * A self-contained anchor element, with its own namespace declarations.
   * `relationshipIds` name `targets`, in their order.
   */
  anchorXml(objectId: number, relationshipIds: readonly string[]): string;
}

export interface SheetCharts {
  readonly parts: ZipPart[];
  readonly overrides: ContentTypeOverride[];
  readonly charts: readonly DrawingObject[];
}

function chart_text(value: string): string {
  return escapeXml(encodeXstring(value));
}

function formula(reference: ChartRange, snapshot: WorkbookSnapshot): string {
  if (reference === "#REF!") return reference;

  const sheet = snapshot.sheets.find((entry) => entry.id === reference.sheet);
  if (!sheet) return "#REF!";
  const start = `$${colToA1(reference.start.col)}$${reference.start.row + 1}`;
  const end = `$${colToA1(reference.end.col)}$${reference.end.row + 1}`;
  return `'${sheet.name.replaceAll("'", "''")}'!${start}:${end}`;
}

/** A `c:title` of `title`, its text drawn as `run`, an `a:defRPr`. */
function rich_title(title: string | undefined, run: string): string {
  if (title === undefined) return "";
  return `<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr>${run}</a:pPr><a:r><a:rPr lang="en-US"/><a:t>${chart_text(title)}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>`;
}

type ReferenceType = "numRef" | "strRef" | "multiLvlStrRef";

/**
 * A reference to `reference`, with `cache` after its formula. Excel reads a
 * chart's points from the cache until it recalculates, and applies cached
 * entries, such as a deleted legend entry, only when the cache is there.
 */
function reference_xml(
  tag: string,
  reference: ChartRange,
  snapshot: WorkbookSnapshot,
  type: ReferenceType,
  cache = "",
): string {
  return `<c:${tag}><c:${type}><c:f>${escapeXml(formula(reference, snapshot))}</c:f>${cache}</c:${type}></c:${tag}>`;
}

/** The text cache of a series name or of one level of categories. */
function str_cache(values: readonly ChartValue[]): string {
  return `<c:strCache><c:ptCount val="${values.length}"/>${points_xml(values, false)}</c:strCache>`;
}

/** The number cache of values or scatter X values, with their format. */
function num_cache(values: readonly ChartValue[], formats: readonly (string | null)[]): string {
  const format = escapeXml(formats.find((code) => code !== null) ?? "General");
  return `<c:numCache><c:formatCode>${format}</c:formatCode><c:ptCount val="${values.length}"/>${points_xml(values, true)}</c:numCache>`;
}

/**
 * The reference type of a category range: a range of several rows and several
 * columns holds one category level per column (or row), which Excel reads
 * from `c:multiLvlStrRef`. Scatter X values are numbers.
 */
function category_type(reference: ChartRange, scatter: boolean): ReferenceType {
  if (scatter) return "numRef";
  const multi_level =
    reference !== "#REF!" &&
    reference.start.row !== reference.end.row &&
    reference.start.col !== reference.end.col;
  return multi_level ? "multiLvlStrRef" : "strRef";
}

function point_count(reference: ChartSource): number {
  if (reference === "#REF!") return 0;
  if (isChartLiteral(reference)) return reference.length;
  return (
    (reference.end.row - reference.start.row + 1) * (reference.end.col - reference.start.col + 1)
  );
}

/** A scatter series needs X values; the renderer plots a series without categories at positions 1..n. */
function position_literal(count: number): string {
  let points = "";
  for (let index = 0; index < count; index++)
    points += `<c:pt idx="${index}"><c:v>${index + 1}</c:v></c:pt>`;
  return `<c:xVal><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="${count}"/>${points}</c:numLit></c:xVal>`;
}

/** One chart over a pivot: its resolved view and the written cells that can hold its points. */
export interface PivotChartData {
  readonly view: ChartView;
  readonly cells?: PivotCells;
}

/** Where the points of a chart over a pivot are in the written cells, on sheet `sheet`. */
interface PivotLink {
  readonly sheet: string;
  readonly points: PointCells;
  /** The native PivotTable whose cells hold the points; the chart is then its PivotChart. */
  readonly pivotTable?: string;
}

type ChartValue = string | number | boolean | null;

/** A `c:pt` for each point that has a value; null points are gaps. */
function points_xml(values: readonly ChartValue[], numeric: boolean): string {
  let points = "";
  for (const [index, value] of values.entries()) {
    if (value === null || (numeric && typeof value !== "number")) continue;
    points += `<c:pt idx="${index}"><c:v>${chart_text(String(value))}</c:v></c:pt>`;
  }
  return points;
}

/** One literal point list: `numLit` for numbers, `strLit` for labels. */
function literal_xml(tag: string, values: readonly ChartValue[], numeric: boolean): string {
  const type = numeric ? "numLit" : "strLit";
  const format = numeric ? "<c:formatCode>General</c:formatCode>" : "";
  return `<c:${tag}><c:${type}>${format}<c:ptCount val="${values.length}"/>${points_xml(values, numeric)}</c:${type}></c:${tag}>`;
}

/**
 * The category levels of `series` as a `c:multiLvlStrCache`. The first
 * `c:lvl` is the innermost level; an outer label has a point only where its
 * group starts.
 */
function levels_cache_xml(series: ChartSeriesView): string {
  let levels = `<c:lvl>${points_xml(series.categories, false)}</c:lvl>`;
  for (const level of series.categoryLevels.toReversed()) {
    levels += `<c:lvl>${points_xml(level.labels, false)}</c:lvl>`;
  }
  return `<c:multiLvlStrCache><c:ptCount val="${series.categories.length}"/>${levels}</c:multiLvlStrCache>`;
}

/** The formula of the cells of rows `rows` and columns `cols` of sheet `sheet`. */
function cells_formula(
  snapshot: WorkbookSnapshot,
  sheet: string,
  rows: readonly number[],
  [c0, c1]: readonly [number, number],
): string {
  const start = { row: rows[0] ?? 0, col: c0 };
  const end = { row: rows.at(-1) ?? 0, col: c1 };
  return escapeXml(formula({ sheet, start, end }, snapshot));
}

/**
 * The categories of `series`: references to the cells of `link`, with the
 * labels as their cache, or literal data without written cells. OOXML has no
 * literal form with levels, so literal levels are a `c:multiLvlStrRef` with
 * the formula `#REF!`, as in a chart whose source was deleted: Excel draws
 * the cache.
 */
function pivot_categories_xml(
  series: ChartSeriesView,
  link: PivotLink | null,
  snapshot: WorkbookSnapshot,
): string {
  const levels = series.categoryLevels.length > 0;
  if (link === null) {
    if (!levels) return literal_xml("cat", series.categories, false);
    return `<c:cat><c:multiLvlStrRef><c:f>#REF!</c:f>${levels_cache_xml(series)}</c:multiLvlStrRef></c:cat>`;
  }

  const reference = cells_formula(snapshot, link.sheet, link.points.rows, link.points.labelCols);
  if (levels) {
    return `<c:cat><c:multiLvlStrRef><c:f>${reference}</c:f>${levels_cache_xml(series)}</c:multiLvlStrRef></c:cat>`;
  }
  const cache = `<c:strCache><c:ptCount val="${series.categories.length}"/>${points_xml(series.categories, false)}</c:strCache>`;
  return `<c:cat><c:strRef><c:f>${reference}</c:f>${cache}</c:strRef></c:cat>`;
}

/** The values of series `index`: a reference to its column of `link` with a cache, or literal data. */
function pivot_values_xml(
  tag: "val" | "yVal",
  series: ChartSeriesView,
  index: number,
  link: PivotLink | null,
  snapshot: WorkbookSnapshot,
): string {
  const col = link?.points.valueCols[index];
  if (link === null || col === undefined) return literal_xml(tag, series.values, true);

  const reference = cells_formula(snapshot, link.sheet, link.points.rows, [col, col]);
  const format = escapeXml(series.numberFormats.find((code) => code !== null) ?? "General");
  const cache = `<c:numCache><c:formatCode>${format}</c:formatCode><c:ptCount val="${series.values.length}"/>${points_xml(series.values, true)}</c:numCache>`;
  return `<c:${tag}><c:numRef><c:f>${reference}</c:f>${cache}</c:numRef></c:${tag}>`;
}

/**
 * Series of a chart over a pivot. With `link`, they read the cells that hold
 * the pivot's values, so Select Data in Excel names real ranges; otherwise
 * they hold literal data.
 */
function pivot_series_xml(
  chart: ChartDefinition,
  view: ChartView,
  link: PivotLink | null,
  snapshot: WorkbookSnapshot,
  xml: XmlBuffer,
): void {
  const scatter = chart.kind === "scatter";
  for (const [index, series] of view.series.entries()) {
    xml.append(`<c:ser><c:idx val="${index}"/><c:order val="${index}"/>`);
    xml.append(`<c:tx><c:v>${chart_text(series.name)}</c:v></c:tx>`);
    xml.append(seriesFormatXml(chart, undefined, index, series.values.length));
    if (scatter) xml.append(position_literal(series.values.length));
    else xml.append(pivot_categories_xml(series, link, snapshot));
    xml.append(pivot_values_xml(scatter ? "yVal" : "val", series, index, link, snapshot));
    xml.append(`${smooth_xml(chart, undefined)}</c:ser>`);
  }
}

/**
 * Where the points of `data` are in the written cells of sheet `sheet`, or
 * null when the chart keeps literal data. Excel reads cells that hold the
 * points in order. A native PivotTable in compact layout or with subtotals
 * has other rows between them, so only its PivotChart reads them, from the
 * PivotTable; its ranges span the table's rows, as Excel's PivotCharts do.
 */
function pivot_link(data: PivotChartData | undefined, sheet: string): PivotLink | null {
  if (data?.cells === undefined) return null;
  const points = locatePoints(data.view, data.cells);
  const pivot_table = data.cells.pivotTable;
  if (points === null || (!points.contiguous && pivot_table === undefined)) return null;
  return { sheet, points, ...(pivot_table === undefined ? {} : { pivotTable: pivot_table }) };
}

/**
 * Series of a chart over cells. With `view`, each reference caches the points
 * the chart shows, as Excel's own save does.
 */
function series_xml(
  chart: ChartDefinition,
  snapshot: WorkbookSnapshot,
  xml: XmlBuffer,
  view: ChartView | undefined,
  members: readonly number[],
): void {
  const scatter = chart.kind === "scatter";
  for (const index of members) {
    const series = chart.series[index];
    if (series === undefined) continue;
    // A combo chart's series takes the format rules of its own kind.
    const own = { ...chart, kind: chartSeriesKind(chart, index) };
    const shown = view?.series[index];
    const cache = (make: (points: ChartSeriesView) => string) =>
      shown === undefined ? "" : make(shown);
    xml.append(`<c:ser><c:idx val="${index}"/><c:order val="${index}"/>`);
    if (series.nameRange !== undefined)
      xml.append(
        reference_xml(
          "tx",
          series.nameRange,
          snapshot,
          "strRef",
          cache((points) => str_cache([points.name])),
        ),
      );
    else if (series.name !== undefined)
      xml.append(`<c:tx><c:v>${chart_text(series.name)}</c:v></c:tx>`);
    xml.append(seriesFormatXml(own, series, index, point_count(series.values)));

    if (series.categories !== undefined && isChartLiteral(series.categories)) {
      // Excel saves number categories as `c:numLit` and text as `c:strLit`; X values are numbers.
      const numeric =
        scatter || series.categories.every((point) => point === null || typeof point === "number");
      xml.append(literal_xml(scatter ? "xVal" : "cat", series.categories, numeric));
    } else if (series.categories !== undefined) {
      const tag = scatter ? "xVal" : "cat";
      const type = category_type(series.categories, scatter);
      const categories = cache((points) => {
        if (type === "multiLvlStrRef") return levels_cache_xml(points);
        return type === "numRef"
          ? num_cache(points.categories, points.categoryFormats)
          : str_cache(points.categories);
      });
      xml.append(reference_xml(tag, series.categories, snapshot, type, categories));
    } else if (scatter) {
      xml.append(position_literal(point_count(series.values)));
    }
    const values_tag = scatter ? "yVal" : "val";
    if (isChartLiteral(series.values)) {
      xml.append(literal_xml(values_tag, series.values, true));
    } else {
      const values = cache((points) => num_cache(points.values, points.numberFormats));
      xml.append(reference_xml(values_tag, series.values, snapshot, "numRef", values));
    }
    xml.append(`${smooth_xml(own, series)}</c:ser>`);
  }
}

interface AxisXml {
  readonly tag: "catAx" | "dateAx" | "valAx";
  readonly id: number;
  readonly crossAxis: number;
  readonly position: string;
  readonly title: string | undefined;
  /** Whether the axis plots values, so it has major gridlines by default. */
  readonly value: boolean;
  readonly format: ChartAxis | undefined;
  readonly flatLabels?: boolean;
  /** On a value axis: whether the category axis puts its points on the tick marks (`midCat`). */
  readonly onTickMarks?: boolean;
  /** Where the axis crosses the other: at zero, or at the far end for a secondary value axis. */
  readonly crosses?: "autoZero" | "max";
  /** The chart's own font, which the axis labels and title inherit. */
  readonly chartText: ChartText | undefined;
}

function axis_xml({
  tag,
  id,
  crossAxis: cross_axis,
  position,
  title,
  value,
  format,
  flatLabels: flat_labels,
  onTickMarks: on_tick_marks,
  crosses = "autoZero",
  chartText: chart_text_font,
}: AxisXml): string {
  // Excel's Format Axis › Multi-level Category Labels. Excel draws one row of
  // labels without the element, so it is written either way, as Excel does.
  const flat = `<c:noMultiLvlLbl val="${flat_labels ? 1 : 0}"/>`;
  // Axis Type: Automatic lets Excel make dates a date axis; Text axis turns that off.
  const automatic = format?.type === "text" ? 0 : 1;
  const category_fields =
    tag === "dateAx"
      ? '<c:auto val="1"/><c:lblOffset val="100"/>'
      : `<c:auto val="${automatic}"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/>${flat}`;
  const major_unit =
    format?.majorUnit === undefined ? "" : `<c:majorUnit val="${format.majorUnit}"/>`;
  const between = on_tick_marks ? "midCat" : "between";
  const tail =
    tag === "valAx" ? `<c:crossBetween val="${between}"/>${major_unit}` : category_fields;
  const deleted = format?.hidden ? 1 : 0;
  const title_run = textRunXml(CHART_AUTOMATIC_AXIS_TITLE_POINTS, chart_text_font);
  const labels = textXml(CHART_AUTOMATIC_TEXT_POINTS, format?.text, chart_text_font);
  return `<c:${tag}><c:axId val="${id}"/>${scalingXml(format, tag === "valAx")}<c:delete val="${deleted}"/><c:axPos val="${position}"/>${gridlinesXml(format, value)}${rich_title(title, title_run)}${axisNumberFormatXml(format)}<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="${format?.labelPosition ?? "nextTo"}"/>${axisLineXml(value)}${labels}<c:crossAx val="${cross_axis}"/><c:crosses val="${crosses}"/>${tail}</c:${tag}>`;
}

/**
 * Element order follows CT_ChartSpace, CT_PlotArea and each CT_*Chart
 * sequence. A chart over a pivot writes the series of `pivot_chart`; when they
 * read the cells of a native PivotTable, the chart is that table's PivotChart,
 * named `[]Sheet!Table` as EPPlus names it, because the file name is unknown.
 */
function chart_xml(
  chart: ChartDefinition,
  sheet: SheetSnapshot,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  pivot_chart?: PivotChartData,
  cell_view?: ChartView,
): Uint8Array {
  const circular = chart.kind === "pie" || chart.kind === "doughnut";
  const link = pivot_link(pivot_chart, sheet.id);
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  xml.append(
    `<c:chartSpace xmlns:c="${CHART_NS}" xmlns:a="${DRAWINGML_NS}" xmlns:r="${RELATIONSHIPS_NS}"><c:roundedCorners val="0"/>`,
  );
  if (chart.legacyStyle !== undefined) xml.append(`<c:style val="${chart.legacyStyle}"/>`);
  if (link?.pivotTable !== undefined) {
    const name = chart_text(`[]${sheet.name}!${link.pivotTable}`);
    xml.append(`<c:pivotSource><c:name>${name}</c:name><c:fmtId val="0"/></c:pivotSource>`);
  }
  const title_run = textRunXml(CHART_AUTOMATIC_TITLE_POINTS, chart.titleText, chart.text);
  xml.append(
    `<c:chart>${rich_title(chart.title, title_run)}<c:autoTitleDeleted val="${chart.title === undefined ? 1 : 0}"/>`,
  );
  if (link?.pivotTable !== undefined) {
    xml.append('<c:pivotFmts><c:pivotFmt><c:idx val="0"/></c:pivotFmt></c:pivotFmts>');
  }
  xml.append("<c:plotArea><c:layout/>");
  // A chart over a pivot is one plot; a combo chart writes a plot per kind and
  // axis, in Excel's order.
  const plots = chartPlots(chart);
  for (const { kind, grouping, secondary, members } of plots) {
    const bar = kind === "column" || kind === "bar";
    const plot = bar ? "barChart" : `${kind}Chart`;
    xml.append(`<c:${plot}>`);
    // Stacked and 100% Stacked; a column or bar chart is otherwise Clustered, a
    // line or area Standard.
    const stacked = grouping !== undefined && (bar || kind === "line" || kind === "area");
    if (bar)
      xml.append(
        `<c:barDir val="${kind === "bar" ? "bar" : "col"}"/><c:grouping val="${stacked ? grouping : "clustered"}"/>`,
      );
    else if (kind === "line" || kind === "area")
      xml.append(`<c:grouping val="${stacked ? grouping : "standard"}"/>`);
    else if (kind === "scatter") xml.append('<c:scatterStyle val="lineMarker"/>');
    // Excel writes `marker` for a radar of lines; each series's `c:marker` says what it draws.
    else if (kind === "radar")
      xml.append(`<c:radarStyle val="${chart.radarFilled === true ? "filled" : "marker"}"/>`);
    xml.append(`<c:varyColors val="${circular ? 1 : 0}"/>`);
    if (pivot_chart) pivot_series_xml(chart, pivot_chart.view, link, snapshot, xml);
    else series_xml(chart, snapshot, xml, cell_view, members);
    xml.append(labelsXml(chart.dataLabels, kind, chart.text));
    if (bar) {
      const gap = stacked ? CHART_AUTOMATIC_STACKED_GAP_WIDTH : CHART_AUTOMATIC_GAP_WIDTH;
      const overlap = stacked ? CHART_AUTOMATIC_STACKED_OVERLAP : CHART_AUTOMATIC_OVERLAP;
      xml.append(
        `<c:gapWidth val="${chart.gapWidth ?? gap}"/><c:overlap val="${chart.overlap ?? overlap}"/>`,
      );
    } else if (kind === "line") {
      // Excel's save of a line chart has it; each series's `c:marker` says what it draws.
      xml.append('<c:marker val="1"/>');
    }
    if (kind === "doughnut") {
      xml.append(
        `<c:firstSliceAng val="0"/><c:holeSize val="${chart.holeSize ?? CHART_AUTOMATIC_HOLE_SIZE}"/>`,
      );
    }
    if (secondary) {
      xml.append(
        `<c:axId val="${SECONDARY_CATEGORY_AXIS_ID}"/><c:axId val="${SECONDARY_VALUE_AXIS_ID}"/>`,
      );
    } else if (!circular) {
      xml.append(`<c:axId val="${CATEGORY_AXIS_ID}"/><c:axId val="${VALUE_AXIS_ID}"/>`);
    }
    xml.append(`</c:${plot}>`);
  }

  // The renderer draws `xTitle` under the plot; a bar chart has its category axis at the left.
  if (!circular) {
    const horizontal_bar = chart.kind === "bar";
    const axes = chart.axes;
    // A radar's value axis stays at the left, as Excel saves it.
    const reversed =
      chart.kind !== "scatter" &&
      chart.kind !== "radar" &&
      (horizontal_bar ? axes?.y : axes?.x)?.reverse === true;
    xml.append(
      axis_xml({
        tag: chart.kind === "scatter" ? "valAx" : date_axis(chart, cell_view) ? "dateAx" : "catAx",
        id: CATEGORY_AXIS_ID,
        crossAxis: VALUE_AXIS_ID,
        position: horizontal_bar ? "l" : "b",
        title: horizontal_bar ? axes?.yTitle : axes?.xTitle,
        value: false,
        format: horizontal_bar ? axes?.y : axes?.x,
        flatLabels: axes?.multiLevelLabels === false,
        chartText: chart.text,
      }),
    );
    xml.append(
      axis_xml({
        tag: "valAx",
        id: VALUE_AXIS_ID,
        crossAxis: CATEGORY_AXIS_ID,
        // With Categories in reverse order, the value axis crosses at the far end, as Excel saves it.
        position: reversed ? (horizontal_bar ? "t" : "r") : horizontal_bar ? "b" : "l",
        title: horizontal_bar ? axes?.xTitle : axes?.yTitle,
        value: true,
        format: horizontal_bar ? axes?.x : axes?.y,
        // Axis position: Excel's area charts put their points on the tick marks, and so does a
        // scatter chart; columns keep a combo chart's categories between them.
        onTickMarks:
          chart.kind === "scatter" ||
          (plots.every(({ kind }) => kind !== "column") &&
            (chart.kind === "line" || chart.kind === "area") &&
            (axes?.x?.onTickMarks ?? chart.kind === "area")),
        chartText: chart.text,
      }),
    );
    // A combo chart's secondary value axis, at the right and without
    // gridlines unless it has them, then its category axis, which Excel
    // deletes until Secondary Horizontal is checked and then draws over the
    // plot. Each crosses the other at its far end, as Excel writes them.
    if (plots.some(({ secondary }) => secondary)) {
      const shown_top = axes?.x2?.hidden === false;
      xml.append(
        axis_xml({
          tag: "valAx",
          id: SECONDARY_VALUE_AXIS_ID,
          crossAxis: SECONDARY_CATEGORY_AXIS_ID,
          position: "r",
          title: axes?.y2Title,
          value: true,
          format: { ...axes?.y2, majorGridlines: axes?.y2?.majorGridlines === true },
          crosses: "max",
          chartText: chart.text,
        }),
      );
      xml.append(
        axis_xml({
          tag: "catAx",
          id: SECONDARY_CATEGORY_AXIS_ID,
          crossAxis: SECONDARY_VALUE_AXIS_ID,
          position: shown_top ? "t" : "b",
          title: axes?.x2Title,
          value: false,
          format: { ...axes?.x2, hidden: !shown_top },
          crosses: shown_top ? "max" : "autoZero",
          chartText: chart.text,
        }),
      );
    }
    // After the axes, as Excel writes it; a scatter or radar chart has no data table.
    if (chart.kind !== "scatter" && chart.kind !== "radar") {
      xml.append(dataTableXml(chart.dataTable));
    }
  }
  xml.append(`${shapeXml(chart.plotArea)}</c:plotArea>`);

  if (chart.legend !== "none") {
    const series = pivot_chart ? pivot_chart.view.series.length : chart.series.length;
    const first = chart.series[0];
    const slices = pivot_chart
      ? (pivot_chart.view.series[0]?.values.length ?? 0)
      : first === undefined
        ? 0
        : point_count(first.values);
    xml.append(legendXml(chart, circular ? slices : series));
  }
  // The chart area and the chart's text in full, so Excel draws them as the renderer does.
  const text = textXml(CHART_AUTOMATIC_TEXT_POINTS, chart.text);
  xml.append(
    `<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>${chartAreaXml(chart.chartArea)}${text}</c:chartSpace>`,
  );
  return xml.finish();
}

function anchor_xml(chart: ChartDefinition, object_id: number, relationship_id: string): string {
  const emu = (pixels: number) => Math.round(pixels * EMU_PER_PIXEL);
  const { anchor } = chart;
  const from = `<xdr:from><xdr:col>${anchor.col}</xdr:col><xdr:colOff>${emu(anchor.offsetX)}</xdr:colOff><xdr:row>${anchor.row}</xdr:row><xdr:rowOff>${emu(anchor.offsetY)}</xdr:rowOff></xdr:from>`;
  const frame = `<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="${object_id}" name="${chart_text(chart.id)}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="${CHART_NS}"><c:chart r:id="${escapeXml(relationship_id)}"/></a:graphicData></a:graphic></xdr:graphicFrame>`;
  // A one-cell anchor keeps the model's pixel size when rows or columns are resized.
  return `<xdr:oneCellAnchor xmlns:xdr="${SPREADSHEET_DRAWING_NS}" xmlns:a="${DRAWINGML_NS}" xmlns:c="${CHART_NS}" xmlns:r="${RELATIONSHIPS_NS}">${from}<xdr:ext cx="${emu(anchor.width)}" cy="${emu(anchor.height)}"/>${frame}<xdr:clientData/></xdr:oneCellAnchor>`;
}

/** `${stem}.xml`, or `${stem}-2.xml` and so on when a kept part already has the name. */
export function freePartName(stem: string, used: ReadonlySet<string>): string {
  let name = `${stem}.xml`;
  for (let suffix = 2; used.has(name.toLowerCase()); suffix++) name = `${stem}-${suffix}.xml`;
  return name;
}

/** Chart parts of one worksheet, or undefined when it has no charts. */
export function writeCharts(
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  sheetNumber: number,
  keptParts: ReadonlySet<string>,
  context: XlsxCodecContext,
  views: {
    /** The data of each chart over a pivot, by chart ID. */
    readonly pivotCharts?: ReadonlyMap<string, PivotChartData>;
    /** The resolved view of each chart over cells, by chart ID, for the caches. */
    readonly cellCharts?: ReadonlyMap<string, ChartView>;
  } = {},
): SheetCharts | undefined {
  if (!sheet.charts?.length) return undefined;

  const parts: ZipPart[] = [];
  const overrides: ContentTypeOverride[] = [];
  const charts: DrawingObject[] = [];
  for (const [index, chart] of sheet.charts.entries()) {
    const part = freePartName(`xl/charts/sheetwrite-chart${sheetNumber}-${index + 1}`, keptParts);
    parts.push({
      name: part,
      data: chart_xml(
        chart,
        sheet,
        snapshot,
        context,
        views.pivotCharts?.get(chart.id),
        views.cellCharts?.get(chart.id),
      ),
    });
    overrides.push({ part, contentType: CHART_CONTENT });
    // Office's Chart Colors and Chart Style parts name the palette and the
    // Chart Styles entry, so Excel and the import keep them.
    const styles: Array<[stem: string, xml: string, type: string, content: string]> = [
      ["colors", chartColorsXml(chart.colors), CHART_COLORS_REL, CHART_COLORS_CONTENT],
    ];
    if (chart.style !== undefined) {
      styles.push(["style", chartStyleXml(chart.style), CHART_STYLE_REL, CHART_STYLE_CONTENT]);
    }
    const relationships = styles.map(([stem, xml, type, content], position) => {
      const name = freePartName(
        `xl/charts/sheetwrite-${stem}${sheetNumber}-${index + 1}`,
        keptParts,
      );
      parts.push({ name, data: new TextEncoder().encode(xml) });
      overrides.push({ part: name, contentType: content });
      return { id: `rId${position + 1}`, type, target: `/${name}` };
    });
    if (relationships.length > 0) {
      parts.push({ name: relationshipsPart(part), data: relationshipsXml(relationships, context) });
    }
    charts.push({
      targets: [{ type: CHART_REL, target: `/${part}` }],
      anchorXml: (object_id, [relationship_id = ""]) =>
        anchor_xml(chart, object_id, relationship_id),
    });
  }
  return { parts, overrides, charts };
}

/** A new worksheet drawing that holds only Sheetwrite's pictures, charts and slicer shapes. */
export function drawingParts(
  part: string,
  objects: readonly DrawingObject[],
  context: XlsxCodecContext,
): { parts: ZipPart[]; override: ContentTypeOverride } {
  const xml = new XmlBuffer(context);
  xml.append(
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="${SPREADSHEET_DRAWING_NS}">`,
  );
  const relationships: { id: string; type: string; target: string }[] = [];
  for (const [index, object] of objects.entries()) {
    const ids = object.targets.map(({ type, target }) => {
      const id = `rId${relationships.length + 1}`;
      relationships.push({ id, type, target });
      return id;
    });
    xml.append(object.anchorXml(index + 1, ids));
  }
  xml.append("</xdr:wsDr>");

  return {
    parts: [
      { name: part, data: xml.finish() },
      { name: relationshipsPart(part), data: relationshipsXml(relationships, context) },
    ],
    override: { part, contentType: DRAWING_CONTENT },
  };
}
