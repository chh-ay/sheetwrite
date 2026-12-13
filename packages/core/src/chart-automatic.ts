/**
 * How the chart renderer draws what a chart definition leaves automatic. The
 * XLSX writer writes these values where Excel would otherwise read an absent
 * element its own way, so Excel draws a Sheetwrite chart as Sheetwrite does.
 */

/** Width in points of a line or scatter series line without a width. */
export const CHART_AUTOMATIC_LINE_POINTS = 2.25;

/** Size in points of an automatic marker. */
export const CHART_AUTOMATIC_MARKER_POINTS = 5;

/** Width in points of a marker's automatic border, in the series color. */
export const CHART_AUTOMATIC_MARKER_BORDER_POINTS = 0.75;

/**
 * Format Data Series › Gap Width of column and bar charts: the gap between
 * category groups, as a percentage of one bar's width.
 */
export const CHART_AUTOMATIC_GAP_WIDTH = 219;

/**
 * Format Data Series › Series Overlap of column and bar charts, a percentage
 * of one bar's width; a negative overlap leaves a gap between the bars.
 */
export const CHART_AUTOMATIC_OVERLAP = -27;

/** Gap Width of a stacked column or bar chart. */
export const CHART_AUTOMATIC_STACKED_GAP_WIDTH = 150;

/** Series Overlap of a stacked column or bar chart: each series's bars sit on the last's. */
export const CHART_AUTOMATIC_STACKED_OVERLAP = 100;

/** Where a chart without a legend position draws its legend. */
export const CHART_AUTOMATIC_LEGEND = "bottom";

/** Size in points of chart text without its own size: axis labels, legend, data labels. */
export const CHART_AUTOMATIC_TEXT_POINTS = 9;

/** Size in points of a chart title without its own size. */
export const CHART_AUTOMATIC_TITLE_POINTS = 14;

/** Size in points of an axis title. */
export const CHART_AUTOMATIC_AXIS_TITLE_POINTS = 10;

/** Doughnut Hole Size of a doughnut chart without one, as a percentage of its radius. */
export const CHART_AUTOMATIC_HOLE_SIZE = 75;

/** Width in points of the border between pie and doughnut slices, in the background color. */
export const CHART_AUTOMATIC_SLICE_BORDER_POINTS = 1.5;
