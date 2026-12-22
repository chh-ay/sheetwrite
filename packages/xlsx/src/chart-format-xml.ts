import type {
  ChartAxis,
  ChartColor,
  ChartColors,
  ChartDash,
  ChartDataLabels,
  ChartDataTable,
  ChartDefinition,
  ChartKind,
  ChartLabelPosition,
  ChartLine,
  ChartLineCap,
  ChartLineCompound,
  ChartLineJoin,
  ChartMarker,
  ChartMarkerSymbol,
  ChartPivotSeries,
  ChartSeries,
  ChartShape,
  ChartText,
} from "@sheetwrite/core";
import {
  CHART_AUTOMATIC_LEGEND,
  CHART_AUTOMATIC_TEXT_POINTS,
  CHART_AUTOMATIC_LINE_POINTS,
  CHART_AUTOMATIC_MARKER_POINTS,
  CHART_AUTOMATIC_SLICE_BORDER_POINTS,
  CHART_PALETTES,
  chartLegendOrder,
  type ChartPaletteColor,
  chartPaletteColor,
  chartPaletteStyle,
} from "@sheetwrite/core/codec";

import { DRAWINGML_NS } from "./format.js";
import {
  escapeXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlLocalName,
} from "./xml.js";

/** The Chart Colors part of MS-ODRAWXML, which names a chart's palette. */
export const CHART_COLORS_CONTENT = "application/vnd.ms-office.chartcolorstyle+xml";
export const CHART_COLORS_REL =
  "http://schemas.microsoft.com/office/2012/relationships/chartColorStyle";
/** The Chart Style part of MS-ODRAWXML, whose `id` names the chart's Chart Styles entry. */
export const CHART_STYLE_CONTENT = "application/vnd.ms-office.chartstyle+xml";
export const CHART_STYLE_REL = "http://schemas.microsoft.com/office/2012/relationships/chartStyle";
const CHART_STYLE_NS = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
/** The entries CT_ChartStyle requires, in its order. */
const STYLE_ENTRIES = [
  "axisTitle",
  "categoryAxis",
  "chartArea",
  "dataLabel",
  "dataPoint",
  "dataPoint3D",
  "dataPointLine",
  "dataPointMarker",
  "dataPointWireframe",
  "dataTable",
  "downBar",
  "dropLine",
  "errorBar",
  "floor",
  "gridlineMajor",
  "gridlineMinor",
  "hiLoLine",
  "leaderLine",
  "legend",
  "plotArea",
  "plotArea3D",
  "seriesAxis",
  "seriesLine",
  "title",
  "trendline",
  "trendlineLabel",
  "upBar",
  "valueAxis",
  "wall",
];
const EMU_PER_POINT = 12_700;
/** DrawingML percentages are thousandths of a percent. */
const PERCENT = 100_000;
/** Excel's widest line, in points. */
const MAX_LINE_POINTS = 1584;
/** A theme has six accent colors. */
const ACCENT_COUNT = 6;

/** Excel's dash types as `a:prstDash` values. */
const DASH_CODES: Readonly<Record<ChartDash, string>> = {
  solid: "solid",
  roundDot: "sysDot",
  squareDot: "sysDash",
  dash: "dash",
  dashDot: "dashDot",
  longDash: "lgDash",
  longDashDot: "lgDashDot",
  longDashDotDot: "lgDashDotDot",
};
/** Label positions as `c:dLblPos` values. */
const POSITION_CODES: Readonly<Record<ChartLabelPosition, string>> = {
  center: "ctr",
  insideEnd: "inEnd",
  insideBase: "inBase",
  outsideEnd: "outEnd",
  left: "l",
  right: "r",
  above: "t",
  below: "b",
  bestFit: "bestFit",
};
const BAR_POSITIONS: readonly ChartLabelPosition[] = [
  "center",
  "insideEnd",
  "insideBase",
  "outsideEnd",
];
const LINE_POSITIONS: readonly ChartLabelPosition[] = ["center", "left", "right", "above", "below"];
/**
 * The label positions Excel's Format Data Labels offers for each kind; Excel
 * repairs a file with another `c:dLblPos`, so only these are written.
 */
const KIND_POSITIONS: Readonly<Record<ChartKind, readonly ChartLabelPosition[]>> = {
  column: BAR_POSITIONS,
  bar: BAR_POSITIONS,
  line: LINE_POSITIONS,
  scatter: LINE_POSITIONS,
  pie: ["center", "insideEnd", "outsideEnd", "bestFit"],
  doughnut: [],
  area: [],
  radar: [],
};

/** Line, scatter and radar series draw a line, so their automatic color is the line's; a Filled Radar's do not. */
const LINE_KINDS: ReadonlySet<ChartKind> = new Set<ChartKind>(["line", "scatter", "radar"]);

/** The automatic color of series or slice `index`: the palette's, or Excel's own when there is none. */
function automatic_color(
  chart: Pick<ChartDefinition, "colors">,
  index: number,
): ChartPaletteColor | undefined {
  return chart.colors === undefined ? undefined : chartPaletteColor(chart.colors, index);
}

// Writing

/** A color of Excel's Colorful Palette 1: an accent and its variation's `lumMod`/`lumOff`. */
interface DefaultPaletteColor {
  readonly theme: string;
  readonly modifiers: string;
}

type WrittenColor = ChartColor | ChartPaletteColor | DefaultPaletteColor;

/**
 * The automatic color series or slice `index` is written with: its palette's
 * color, or Excel's Colorful Palette 1 color, as Excel's own save writes each
 * series's color. Without it Excel colors the series by its legacy rules,
 * which differ past the sixth series.
 */
function written_color(
  chart: Pick<ChartDefinition, "colors">,
  index: number,
): ChartPaletteColor | DefaultPaletteColor {
  if (chart.colors !== undefined) return chartPaletteColor(chart.colors, index);
  return {
    theme: `accent${(index % ACCENT_COUNT) + 1}`,
    modifiers:
      DEFAULT_VARIATIONS[Math.floor(index / ACCENT_COUNT) % DEFAULT_VARIATIONS.length] ?? "",
  };
}

function color_xml(color: WrittenColor): string {
  if (typeof color !== "string") {
    if ("modifiers" in color) {
      return color.modifiers === ""
        ? `<a:schemeClr val="${color.theme}"/>`
        : `<a:schemeClr val="${color.theme}">${color.modifiers}</a:schemeClr>`;
    }
    const { theme, mix } = color;
    if (mix === 0) return `<a:schemeClr val="${theme}"/>`;
    const [name, amount] = modifier_of(mix);
    return `<a:schemeClr val="${theme}"><a:${name} val="${amount}"/></a:schemeClr>`;
  }
  return color.startsWith("#")
    ? `<a:srgbClr val="${color.slice(1).toUpperCase()}"/>`
    : `<a:schemeClr val="${escapeXml(color)}"/>`;
}

function fill_xml(fill: WrittenColor | undefined): string {
  if (fill === undefined) return "";
  return fill === "none" ? "<a:noFill/>" : `<a:solidFill>${color_xml(fill)}</a:solidFill>`;
}

function line_xml(line: ChartLine | undefined, color: WrittenColor | undefined): string {
  const dash = line?.dash === undefined ? "" : `<a:prstDash val="${DASH_CODES[line.dash]}"/>`;
  const join = line?.join === undefined ? "" : JOIN_XML[line.join];
  const attributes =
    (line?.width === undefined ? "" : ` w="${Math.round(line.width * EMU_PER_POINT)}"`) +
    (line?.cap === undefined ? "" : ` cap="${CAP_CODES[line.cap]}"`) +
    (line?.compound === undefined ? "" : ` cmpd="${COMPOUND_CODES[line.compound]}"`);
  // CT_LineProperties: the fill, the dash, then the join.
  const content = fill_xml(color) + dash + join;
  if (content === "" && attributes === "") return "";
  return `<a:ln${attributes}>${content}</a:ln>`;
}

/** DrawingML's `cap` codes of the Cap types. */
const CAP_CODES: Readonly<Record<ChartLineCap, string>> = {
  flat: "flat",
  square: "sq",
  round: "rnd",
};

/** DrawingML's `cmpd` codes of the Compound types. */
const COMPOUND_CODES: Readonly<Record<ChartLineCompound, string>> = {
  single: "sng",
  double: "dbl",
  thickThin: "thickThin",
  thinThick: "thinThick",
  triple: "tri",
};

/** The join element of each Join type; Excel writes a miter with its 800% limit. */
const JOIN_XML: Readonly<Record<ChartLineJoin, string>> = {
  round: "<a:round/>",
  bevel: "<a:bevel/>",
  miter: '<a:miter lim="800000"/>',
};

/** The Join type of an `a:ln`'s join element. */
function join_of(outline: XmlElement): ChartLineJoin | undefined {
  if (xmlChild(outline, "round")) return "round";
  if (xmlChild(outline, "bevel")) return "bevel";
  return xmlChild(outline, "miter") ? "miter" : undefined;
}

/**
 * A `c:spPr` with `shape`, or nothing when it sets nothing. `automatic`
 * fills the shape, or colors its line when `line` is true.
 */
export function shapeXml(
  shape: ChartShape | undefined,
  automatic?: ChartPaletteColor | DefaultPaletteColor,
  line = false,
): string {
  const content =
    fill_xml(shape?.fill ?? (line ? undefined : automatic)) +
    line_xml(shape?.line, shape?.line?.color ?? (line ? automatic : undefined));
  return content === "" ? "" : `<c:spPr>${content}</c:spPr>`;
}

/**
 * The marker a line or scatter series draws, in full. Excel reads an absent
 * marker, symbol or size as its automatic marker, which varies by series, so
 * the writer writes this: none on a line series without markers, and a
 * circle of the automatic size otherwise.
 */
export function drawnMarker(kind: ChartKind, marker: ChartMarker | undefined): ChartMarker {
  const symbol =
    marker === undefined && (kind === "line" || kind === "radar")
      ? "none"
      : (marker?.symbol ?? "circle");
  if (symbol === "none") return { symbol };
  const { fill, line } = marker ?? {};
  return {
    symbol,
    size: marker?.size ?? CHART_AUTOMATIC_MARKER_POINTS,
    ...(fill === undefined ? {} : { fill }),
    ...(line === undefined ? {} : { line }),
  };
}

/** A `c:marker`; its `c:spPr` holds the Fill and Border, or the palette's automatic color. */
function marker_xml(marker: ChartMarker, automatic: WrittenColor | undefined): string {
  const size = marker.size === undefined ? "" : `<c:size val="${marker.size}"/>`;
  const shape =
    marker.symbol === "none"
      ? ""
      : fill_xml(marker.fill ?? automatic) + line_xml(marker.line, marker.line?.color ?? automatic);
  const properties = shape === "" ? "" : `<c:spPr>${shape}</c:spPr>`;
  return `<c:marker><c:symbol val="${marker.symbol}"/>${size}${properties}</c:marker>`;
}

/**
 * The line a line or scatter series draws. Excel draws an absent width with
 * its own default and an absent scatter line as a line, so the writer writes
 * this: the automatic width, and no line on a scatter series without one.
 */
export function drawnLine(kind: ChartKind, line: ChartLine | undefined): ChartLine {
  if (kind === "scatter" && line === undefined) return { color: "none" };
  // Excel's lines have flat caps and miter joins unless told; the renderer's are round.
  return { width: CHART_AUTOMATIC_LINE_POINTS, cap: "round", join: "round", ...line };
}

/**
 * A `c:dLbls` for `labels`, or nothing without labels. `fonts` are the
 * fonts the labels inherit: the chart's labels' and the chart's.
 */
export function labelsXml(
  labels: ChartDataLabels | undefined,
  kind: ChartKind,
  ...fonts: (ChartText | undefined)[]
): string {
  if (labels === undefined) return "";
  const format =
    labels.numberFormat === undefined
      ? ""
      : `<c:numFmt formatCode="${escapeXml(labels.numberFormat)}" sourceLinked="0"/>`;
  const position =
    labels.position !== undefined && KIND_POSITIONS[kind].includes(labels.position)
      ? `<c:dLblPos val="${POSITION_CODES[labels.position]}"/>`
      : "";
  const flag = (on: boolean | undefined) => `val="${on ? 1 : 0}"`;
  const percent = kind === "pie" || kind === "doughnut" ? labels.percent : false;
  const text = textXml(CHART_AUTOMATIC_TEXT_POINTS, labels.text, ...fonts);
  return `<c:dLbls>${format}${text}${position}<c:showLegendKey val="0"/><c:showVal ${flag(labels.value)}/><c:showCatName ${flag(labels.category)}/><c:showSerName ${flag(labels.seriesName)}/><c:showPercent ${flag(percent)}/><c:showBubbleSize val="0"/></c:dLbls>`;
}

/** Excel's chart text color, Text 1 at 65%: #595959 on white. */
const TEXT_FILL_XML =
  '<a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill>';
/** DrawingML font sizes are in hundredths of a point. */
const FONT_SIZE_UNITS = 100;

/**
 * An `a:defRPr` for text in `fonts`, the first that sets each field winning:
 * `points` without a size, and Excel's grey without a color. Every field is
 * written, so Excel draws the text as the renderer does whatever its chart
 * style says.
 */
export function textRunXml(points: number, ...fonts: (ChartText | undefined)[]): string {
  const size = fonts.find((font) => font?.size !== undefined)?.size ?? points;
  const color = fonts.find((font) => font?.color !== undefined)?.color;
  const bold = fonts.find((font) => font?.bold !== undefined)?.bold === true;
  const italic = fonts.find((font) => font?.italic !== undefined)?.italic === true;
  const fill = color === undefined ? TEXT_FILL_XML : fill_xml(color);
  return `<a:defRPr sz="${Math.round(size * FONT_SIZE_UNITS)}" b="${bold ? 1 : 0}" i="${italic ? 1 : 0}">${fill}</a:defRPr>`;
}

/** A `c:txPr` for text in `fonts`, as `textRunXml` resolves them. */
export function textXml(points: number, ...fonts: (ChartText | undefined)[]): string {
  return `<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr>${textRunXml(points, ...fonts)}</a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>`;
}

/** Text 1 at 15%, #D9D9D9 on white: Excel's gridlines, category axis line and chart area border. */
const GRID_FILL_XML =
  '<a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill>';
/** Text 1 at 5%, #F2F2F2 on white: Excel's minor gridlines. */
const MINOR_GRID_FILL_XML =
  '<a:solidFill><a:schemeClr val="tx1"><a:lumMod val="5000"/><a:lumOff val="95000"/></a:schemeClr></a:solidFill>';
/** Excel's gridlines, axis line and chart area border: 0.75 pt. */
const GRID_LINE_POINTS = 0.75;
const GRID_LINE_XML = `<a:ln w="${GRID_LINE_POINTS * EMU_PER_POINT}">${GRID_FILL_XML}</a:ln>`;
/** Excel's border between pie slices: Background 1, so it reads as a gap. */
const SLICE_BORDER_XML = `<a:ln w="${CHART_AUTOMATIC_SLICE_BORDER_POINTS * EMU_PER_POINT}"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln>`;

/** The `c:spPr` of an axis: no value axis line, and the category axis line in the gridlines' grey. */
export function axisLineXml(value: boolean): string {
  return `<c:spPr><a:noFill/>${value ? "<a:ln><a:noFill/></a:ln>" : GRID_LINE_XML}</c:spPr>`;
}

/**
 * The chart area's `c:spPr`: Excel's white chart with a thin grey border, or
 * `shape`'s fill and line where it sets them. A line without a color is the
 * grey border at the line's width.
 */
export function chartAreaXml(shape: ChartShape | undefined): string {
  const fill = fill_xml(shape?.fill) || '<a:solidFill><a:schemeClr val="bg1"/></a:solidFill>';
  const line = shape?.line;
  const outline =
    line?.color === undefined
      ? `<a:ln w="${Math.round((line?.width ?? GRID_LINE_POINTS) * EMU_PER_POINT)}">${GRID_FILL_XML}</a:ln>`
      : line_xml(line, line.color);
  return `<c:spPr>${fill}${outline}</c:spPr>`;
}

/**
 * The chart area of a file: `shape` without a colorless border of Excel's
 * 0.75 pt, which is the border the renderer draws for a chart area without one.
 */
export function chartAreaOf(shape: ChartShape | undefined): ChartShape | undefined {
  const line = shape?.line;
  if (!shape || !line || line.color !== undefined || line.dash !== undefined) return shape;
  if (line.width !== GRID_LINE_POINTS) return shape;
  return shape.fill === undefined ? undefined : { fill: shape.fill };
}

/**
 * The own format of one series of a PivotChart as its `c:pivotFmt` number
 * `index`. Excel gives the series the automatic color of its place where the
 * format says none.
 */
export function pivotFormatXml(
  chart: ChartDefinition,
  series: ChartPivotSeries,
  index: number,
): string {
  const kind = series.kind ?? chart.kind;
  const line = LINE_KINDS.has(kind) && !(kind === "radar" && chart.radarFilled === true);
  const shape = line ? { ...series, line: drawnLine(kind, series.line) } : series;
  const marker = line ? drawnMarker(kind, series.marker) : ({ symbol: "none" } as const);
  return `<c:pivotFmt><c:idx val="${index}"/>${shapeXml(shape, undefined, line)}${marker_xml(marker, undefined)}</c:pivotFmt>`;
}

/**
 * What a `c:ser` holds between its `c:tx` and its data: the series's shape,
 * markers, the slice colors of a pie and its data labels. `points` counts
 * the slices.
 */
export function seriesFormatXml(
  chart: ChartDefinition,
  series: ChartSeries | undefined,
  index: number,
  points: number,
): string {
  const { kind } = chart;
  const round = kind === "pie" || kind === "doughnut";
  const line = LINE_KINDS.has(kind) && !(kind === "radar" && chart.radarFilled === true);
  const automatic = written_color(chart, index);
  const shape = line ? { ...series, line: drawnLine(kind, series?.line) } : series;
  let xml = shapeXml(shape, round ? undefined : automatic, line);
  if (line) xml += marker_xml(drawnMarker(kind, series?.marker), automatic);
  // Excel draws a negative bar without its fill unless told otherwise.
  else if (kind === "column" || kind === "bar") xml += '<c:invertIfNegative val="0"/>';
  // A pie's slices each take the palette's next color, as Excel writes them,
  // with Excel's white border unless the series sets its own.
  if (round) {
    const slice_border = series?.line === undefined ? SLICE_BORDER_XML : "";
    for (let point = 0; point < points; point++) {
      xml += `<c:dPt><c:idx val="${point}"/><c:bubble3D val="0"/><c:spPr>${fill_xml(written_color(chart, point))}${slice_border}</c:spPr></c:dPt>`;
    }
  }
  return xml + labelsXml(series?.dataLabels, kind, chart.dataLabels?.text, chart.text);
}

/** `c:scaling` of an axis; bounds apply to value axes only. */
export function scalingXml(axis: ChartAxis | undefined, value: boolean): string {
  const max = value && axis?.max !== undefined ? `<c:max val="${axis.max}"/>` : "";
  const min = value && axis?.min !== undefined ? `<c:min val="${axis.min}"/>` : "";
  const orientation = !value && axis?.reverse ? "maxMin" : "minMax";
  return `<c:scaling><c:orientation val="${orientation}"/>${max}${min}</c:scaling>`;
}

/** The gridlines of an axis, in Excel's greys: by default, major gridlines on the value axis only. */
export function gridlinesXml(axis: ChartAxis | undefined, value: boolean): string {
  return (
    ((axis?.majorGridlines ?? value)
      ? `<c:majorGridlines><c:spPr>${GRID_LINE_XML}</c:spPr></c:majorGridlines>`
      : "") +
    (axis?.minorGridlines
      ? `<c:minorGridlines><c:spPr><a:ln w="${GRID_LINE_POINTS * EMU_PER_POINT}">${MINOR_GRID_FILL_XML}</a:ln></c:spPr></c:minorGridlines>`
      : "")
  );
}

export function axisNumberFormatXml(axis: ChartAxis | undefined): string {
  return axis?.numberFormat === undefined
    ? '<c:numFmt formatCode="General" sourceLinked="1"/>'
    : `<c:numFmt formatCode="${escapeXml(axis.numberFormat)}" sourceLinked="0"/>`;
}

/** `c:legendPos` codes of the legend positions. */
const LEGEND_CODES = { top: "t", right: "r", bottom: "b", left: "l", topRight: "tr" } as const;

/**
 * A chart's `c:dTable`, as Excel 16.0.20625 writes it: all four flags, the
 * borders on unless turned off and the legend keys off unless on. Empty for
 * a chart without a data table.
 */
export function dataTableXml(table: ChartDataTable | undefined): string {
  if (table === undefined) return "";
  const flag = (on: boolean): number => (on ? 1 : 0);
  return `<c:dTable><c:showHorzBorder val="${flag(table.horizontalBorders !== false)}"/><c:showVertBorder val="${flag(table.verticalBorders !== false)}"/><c:showOutline val="${flag(table.outline !== false)}"/><c:showKeys val="${flag(table.legendKeys === true)}"/></c:dTable>`;
}

type LegendChart = Parameters<typeof chartLegendOrder>[0];

/**
 * The series at each place of a legend of `count` entries, as Excel
 * 16.0.20625 numbers a `c:legendEntry`: by its place in the legend, whose
 * order `chartLegendOrder` gives. Null for a pie or doughnut, whose legend
 * lists its slices in order.
 */
function legend_series(chart: LegendChart, count: number): readonly number[] | null {
  return chart.kind === "pie" || chart.kind === "doughnut" ? null : chartLegendOrder(chart, count);
}

/**
 * A chart's `c:legend`, as Excel writes it: its position, a deleted
 * `c:legendEntry` for each deleted entry, and whether it overlays the plot.
 * `count` is the number of legend entries: series, or slices of a pie.
 */
export function legendXml(chart: ChartDefinition, count: number): string {
  const position =
    LEGEND_CODES[
      chart.legend === undefined || chart.legend === "none" ? CHART_AUTOMATIC_LEGEND : chart.legend
    ];
  const order = legend_series(chart, count);
  const deleted = (chart.deletedLegendEntries ?? [])
    .filter((index) => index < count)
    .map((index) => (order === null ? index : order.indexOf(index)))
    .toSorted((left, right) => left - right)
    .map((place) => `<c:legendEntry><c:idx val="${place}"/><c:delete val="1"/></c:legendEntry>`)
    .join("");
  const text = textXml(CHART_AUTOMATIC_TEXT_POINTS, chart.legendText, chart.text);
  return `<c:legend><c:legendPos val="${position}"/>${deleted}<c:overlay val="${chart.legendOverlay ? 1 : 0}"/>${text}</c:legend>`;
}

/**
 * The `cs:variation` steps of Excel's Colorful Palette 1, which colors the
 * series after the sixth: darker and lighter variations of the accents.
 */
const DEFAULT_VARIATIONS = [
  "",
  '<a:lumMod val="60000"/>',
  '<a:lumMod val="80000"/><a:lumOff val="20000"/>',
  '<a:lumMod val="80000"/>',
  '<a:lumMod val="60000"/><a:lumOff val="40000"/>',
  '<a:lumMod val="50000"/>',
  '<a:lumMod val="70000"/><a:lumOff val="30000"/>',
  '<a:lumMod val="70000"/>',
  '<a:lumMod val="50000"/><a:lumOff val="50000"/>',
];
const DEFAULT_VARIATIONS_XML = DEFAULT_VARIATIONS.map(
  (modifiers) => `<cs:variation>${modifiers}</cs:variation>`,
).join("");
/** The six accents of Colorful Palette 1, in order. */
const DEFAULT_ACCENTS_XML = Array.from(
  { length: ACCENT_COUNT },
  (_, index) => `<a:schemeClr val="accent${index + 1}"/>`,
).join("");

/**
 * The Chart Colors part of a chart whose palette is `colors`, or Excel's
 * Colorful Palette 1 without one. Excel colors a chart without the part by
 * its legacy rules, which shade the accents once a chart has more than six
 * series, so every chart gets one.
 */
export function chartColorsXml(colors: ChartColors | undefined): string {
  const head = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cs:colorStyle xmlns:cs="${CHART_STYLE_NS}" xmlns:a="${DRAWINGML_NS}"`;
  if (colors === undefined) {
    return `${head} meth="cycle" id="10">${DEFAULT_ACCENTS_XML}${DEFAULT_VARIATIONS_XML}</cs:colorStyle>`;
  }
  const { method, colors: themes } = chartPaletteStyle(colors);
  const entries = themes.map((theme) => `<a:schemeClr val="${theme}"/>`).join("");
  return `${head} meth="${method}">${entries}</cs:colorStyle>`;
}

/**
 * A Chart Style part with the ID `id`. The chart XML holds every format the
 * chart draws, so each entry refers to the theme's first style and none
 * adds to it; the part only names the chart's Chart Styles entry.
 */
export function chartStyleXml(id: number): string {
  const entry = (name: string) =>
    `<cs:${name}><cs:lnRef idx="0"/><cs:fillRef idx="0"/><cs:effectRef idx="0"/><cs:fontRef idx="minor"/></cs:${name}>`;
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cs:chartStyle xmlns:cs="${CHART_STYLE_NS}" xmlns:a="${DRAWINGML_NS}" id="${id}">${STYLE_ENTRIES.map(entry).join("")}</cs:chartStyle>`;
}

// Reading

function boolean_of(element: XmlElement | undefined): boolean | undefined {
  if (!element) return undefined;
  // A CT_Boolean without `val` is true.
  return ["1", "true", undefined].includes(xmlAttribute(element, "val"));
}

/**
 * The legend fields of a `c:legend`: an absent `c:legendPos` is on the right,
 * as Excel draws it. `count` is the number of legend entries, and `chart`
 * decides their order (see {@link legend_series}).
 */
export function readLegend(
  legend: XmlElement,
  chart: Omit<LegendChart, "legend">,
  count: number,
): Pick<ChartDefinition, "legend" | "legendOverlay" | "deletedLegendEntries"> {
  const code = value_of(legend, "legendPos") ?? "r";
  const position =
    (Object.keys(LEGEND_CODES) as (keyof typeof LEGEND_CODES)[]).find(
      (name) => LEGEND_CODES[name] === code,
    ) ?? "right";
  const order = legend_series({ ...chart, legend: position }, count);
  const deleted = xmlChildren(legend, "legendEntry")
    .filter((entry) => boolean_of(xmlChild(entry, "delete")))
    .map((entry) => Number(value_of(entry, "idx") ?? Number.NaN))
    .filter((place) => Number.isInteger(place) && place >= 0 && place < count)
    .map((place) => (order === null ? place : (order[place] ?? place)))
    .toSorted((left, right) => left - right);
  return {
    legend: position,
    ...(boolean_of(xmlChild(legend, "overlay")) ? { legendOverlay: true } : {}),
    ...(deleted.length > 0 ? { deletedLegendEntries: [...new Set(deleted)] } : {}),
  };
}

function value_of(element: XmlElement | undefined, name: string): string | undefined {
  const node = element && xmlChild(element, name);
  return node && xmlAttribute(node, "val");
}

/**
 * A color as `ChartColor`, or as `theme:shade:amount` (or `tint`) for a theme
 * color with one shade or tint, which only a palette's automatic color can
 * be. Undefined for other colors.
 */
function color_key(element: XmlElement | undefined): string | undefined {
  const color = element?.children[0];
  const value = color && xmlAttribute(color, "val");
  if (!color || value === undefined) return undefined;
  const name = xmlLocalName(color.name);
  if (name === "srgbClr" && /^[\da-f]{6}$/i.test(value)) return `#${value.toLowerCase()}`;
  if (name !== "schemeClr" || color.children.length > 1) return undefined;
  const modifier = color.children[0];
  if (!modifier) return value;
  return `${value}:${xmlLocalName(modifier.name)}:${xmlAttribute(modifier, "val")}`;
}

/** The `a:shade` or `a:tint` of a palette color, as its name and amount. */
function modifier_of(mix: number): [name: string, amount: number] {
  return [mix < 0 ? "shade" : "tint", Math.round((1 - Math.abs(mix)) * PERCENT)];
}

function palette_key({ theme, mix }: ChartPaletteColor): string {
  return mix === 0 ? theme : `${theme}:${modifier_of(mix).join(":")}`;
}

const CHART_COLOR = /^(?:#[\da-f]{6}|accent[1-6])$/;
const MARKER_SYMBOLS: ReadonlySet<string> = new Set<ChartMarkerSymbol>([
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
]);
/** Excel's marker sizes, in points. */
const MIN_MARKER_POINTS = 2;
const MAX_MARKER_POINTS = 72;

/** The color of a fill choice: `none`, a model color, or undefined when automatic or not modelled. */
function fill_of(parent: XmlElement, automatic: string | undefined): ChartColor | undefined {
  if (xmlChild(parent, "noFill")) return "none";
  const key = color_key(xmlChild(parent, "solidFill"));
  return key !== undefined && key !== automatic && CHART_COLOR.test(key) ? key : undefined;
}

/** `fields` without its undefined entries, or undefined when none is left. */
function defined<T extends object>(fields: T): T | undefined {
  const entries = Object.entries(fields).filter(([, entry]) => entry !== undefined);
  return entries.length === 0 ? undefined : (Object.fromEntries(entries) as T);
}

function number_of(element: XmlElement | undefined, name: string): number | undefined {
  const text = value_of(element, name);
  const read = Number(text);
  return text !== undefined && Number.isFinite(read) ? read : undefined;
}

/** The format code of a `c:numFmt` that is not linked to the source cells. */
function format_of(parent: XmlElement): string | undefined {
  const format = xmlChild(parent, "numFmt");
  const linked = format && ["1", "true"].includes(xmlAttribute(format, "sourceLinked") ?? "");
  return format && !linked ? xmlAttribute(format, "formatCode") || undefined : undefined;
}

function code_name<T extends string>(
  codes: Readonly<Record<T, string>>,
  code: string | undefined,
): T | undefined {
  return (Object.keys(codes) as T[]).find((name) => codes[name] === code);
}

/**
 * The fill and line of a `c:spPr`. A color equal to `automatic`, the
 * automatic color of this series, is automatic: it fills the shape, or
 * colors its line when `line` is true.
 */
export function readShape(
  properties: XmlElement | undefined,
  automatic?: ChartPaletteColor,
  line = false,
): ChartShape | undefined {
  if (!properties) return undefined;
  const key = automatic && palette_key(automatic);
  const outline = xmlChild(properties, "ln");
  const width = Number(outline && xmlAttribute(outline, "w")) / EMU_PER_POINT;
  return defined<ChartShape>({
    fill: fill_of(properties, line ? undefined : key),
    line:
      outline &&
      defined({
        color: fill_of(outline, line ? key : undefined),
        width: width >= 0 && width <= MAX_LINE_POINTS ? width : undefined,
        dash: code_name(DASH_CODES, value_of(outline, "prstDash")),
        cap: code_name(CAP_CODES, xmlAttribute(outline, "cap")),
        join: join_of(outline),
        compound: code_name(COMPOUND_CODES, xmlAttribute(outline, "cmpd")),
      }),
  });
}

/** Excel's font sizes, in points. */
const MIN_FONT_POINTS = 1;
const MAX_FONT_POINTS = 400;

/**
 * The font of a `c:txPr` or `c:rich`: its first paragraph's default run, or
 * its first run. Only what differs from the text it inherits is kept: a size
 * other than `points`, a model color (Excel's grey is no color), bold and
 * italic.
 */
export function readText(
  properties: XmlElement | undefined,
  points: number,
): ChartText | undefined {
  const paragraph = properties && xmlChild(properties, "p");
  if (!paragraph) return undefined;
  const paragraph_properties = xmlChild(paragraph, "pPr");
  const first_run = xmlChild(paragraph, "r");
  const run =
    (paragraph_properties && xmlChild(paragraph_properties, "defRPr")) ??
    (first_run && xmlChild(first_run, "rPr"));
  if (!run) return undefined;
  const size = Number(xmlAttribute(run, "sz")) / FONT_SIZE_UNITS;
  const color = color_key(xmlChild(run, "solidFill"));
  const on = (name: string) => ["1", "true"].includes(xmlAttribute(run, name) ?? "");
  return defined<ChartText>({
    size: size >= MIN_FONT_POINTS && size <= MAX_FONT_POINTS && size !== points ? size : undefined,
    color: color !== undefined && CHART_COLOR.test(color) ? color : undefined,
    bold: on("b") ? true : undefined,
    italic: on("i") ? true : undefined,
  });
}

/**
 * The data labels of a `c:dLbls`, with only their shown parts. Labels that
 * show nothing are `{}` where `empty` holds, so they hide the chart's labels,
 * and undefined elsewhere.
 */
function read_labels(labels: XmlElement | undefined, empty: boolean): ChartDataLabels | undefined {
  if (!labels) return undefined;
  const shown = (name: string) => (boolean_of(xmlChild(labels, name)) ? true : undefined);
  const parts = defined<ChartDataLabels>({
    value: shown("showVal"),
    category: shown("showCatName"),
    seriesName: shown("showSerName"),
    percent: shown("showPercent"),
  });
  if (!parts && !empty) return undefined;
  return {
    ...parts,
    ...defined<ChartDataLabels>({
      position: code_name(POSITION_CODES, value_of(labels, "dLblPos")),
      numberFormat: format_of(labels),
      text: readText(xmlChild(labels, "txPr"), CHART_AUTOMATIC_TEXT_POINTS),
    }),
  };
}

/** The data labels of a chart's plot, which every series shows. */
export function readChartLabels(plot: XmlElement): ChartDataLabels | undefined {
  return read_labels(xmlChild(plot, "dLbls"), false);
}

/**
 * The format of series `index`, a `c:ser`. Without a palette, Excel's
 * automatic colors are the six accents in order.
 */
export function readSeriesFormat(
  series: XmlElement,
  chart: Pick<ChartDefinition, "kind" | "colors" | "dataLabels" | "radarFilled">,
  index: number,
): Pick<ChartSeries, "fill" | "line" | "marker" | "smooth" | "dataLabels"> {
  const automatic = automatic_color(chart, index) ?? {
    theme: `accent${(index % ACCENT_COUNT) + 1}`,
    mix: 0,
  };
  const marker = xmlChild(series, "marker");
  const symbol = value_of(marker, "symbol");
  const size = number_of(marker, "size");
  const markers =
    LINE_KINDS.has(chart.kind) && !(chart.kind === "radar" && chart.radarFilled === true);
  const marker_shape = xmlChild(marker ?? series, "spPr");
  const marker_fill = marker ? readShape(marker_shape, automatic, false)?.fill : undefined;
  const marker_line = marker ? readShape(marker_shape, automatic, true)?.line : undefined;
  // Excel smooths a line or scatter series without `c:smooth`; a radar series has none.
  const smooth =
    (chart.kind === "line" || chart.kind === "scatter") &&
    (boolean_of(xmlChild(series, "smooth")) ?? true);
  return {
    ...readShape(xmlChild(series, "spPr"), automatic, markers),
    ...defined({
      smooth: smooth ? true : undefined,
      // Excel draws its automatic marker on a line or scatter series without one.
      marker:
        (marker &&
          defined<ChartMarker>({
            symbol:
              symbol !== undefined && MARKER_SYMBOLS.has(symbol)
                ? (symbol as ChartMarkerSymbol)
                : undefined,
            size:
              size !== undefined &&
              Number.isInteger(size) &&
              size >= MIN_MARKER_POINTS &&
              size <= MAX_MARKER_POINTS
                ? size
                : undefined,
            fill: marker_fill,
            line: marker_line,
          })) ??
        (markers ? {} : undefined),
      dataLabels: read_labels(xmlChild(series, "dLbls"), chart.dataLabels !== undefined),
    }),
  };
}

/** Format Axis › Label Position from `c:tickLblPos`; `nextTo`, the default, is absent. */
function label_position_of(position: string | undefined): ChartAxis["labelPosition"] {
  return position === "low" || position === "high" || position === "none" ? position : undefined;
}

/**
 * The format of a `c:catAx`, `c:dateAx` or `c:valAx`. `value` tells whether
 * it plots values, so it has major gridlines by default.
 */
export function readAxis(axis: XmlElement | undefined, value: boolean): ChartAxis | undefined {
  if (!axis) return undefined;
  // Bounds and units belong to value axes, which a scatter chart's X axis is too.
  const bounded = xmlLocalName(axis.name) === "valAx";
  const scaling = xmlChild(axis, "scaling");
  let min = bounded ? number_of(scaling, "min") : undefined;
  let max = bounded ? number_of(scaling, "max") : undefined;
  if (min !== undefined && max !== undefined && min >= max) [min, max] = [undefined, undefined];
  const major_unit = bounded ? number_of(axis, "majorUnit") : undefined;
  const major = xmlChild(axis, "majorGridlines") !== undefined;
  return defined<ChartAxis>({
    min,
    max,
    majorUnit: major_unit !== undefined && major_unit > 0 ? major_unit : undefined,
    numberFormat: format_of(axis),
    majorGridlines: major === value ? undefined : major,
    minorGridlines: xmlChild(axis, "minorGridlines") ? true : undefined,
    // Categories in reverse order; a value axis in reverse order is not drawn.
    reverse: !bounded && value_of(scaling, "orientation") === "maxMin" ? true : undefined,
    hidden: boolean_of(xmlChild(axis, "delete")) ? true : undefined,
    labelPosition: label_position_of(value_of(axis, "tickLblPos")),
    // Axis Type: a category axis with Automatic off is a Text axis, a date axis with it off a Date axis.
    type:
      bounded || boolean_of(xmlChild(axis, "auto")) !== false
        ? undefined
        : xmlLocalName(axis.name) === "dateAx"
          ? "date"
          : "text",
  });
}

/**
 * A plot area's `c:dTable` as a data table: a border only when it is off,
 * the legend keys only when they are on. A flag the file leaves out is off.
 */
export function readDataTable(table: XmlElement | undefined): ChartDataTable | undefined {
  if (!table) return undefined;
  const on = (name: string): boolean => boolean_of(xmlChild(table, name)) === true;
  return {
    ...(on("showKeys") ? { legendKeys: true } : {}),
    ...(on("showHorzBorder") ? {} : { horizontalBorders: false }),
    ...(on("showVertBorder") ? {} : { verticalBorders: false }),
    ...(on("showOutline") ? {} : { outline: false }),
  };
}

/** The palette a Chart Colors part names; undefined for Colorful Palette 1 and unknown palettes. */
export function readChartColors(root: XmlElement): ChartColors | undefined {
  const method = xmlAttribute(root, "meth");
  const colors = xmlChildren(root, "schemeClr")
    .map((color) => xmlAttribute(color, "val"))
    .join();
  return CHART_PALETTES.find((palette) => {
    const style = chartPaletteStyle(palette);
    return style.method === method && style.colors.join() === colors;
  });
}
