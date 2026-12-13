import type { ChartEdgeReserve, WorkbookThemeColors } from "@sheetwrite/core";

/** Box size in CSS pixels. */
export interface ChartSize {
  /** Width in CSS pixels; a negative width draws as `0`. */
  width: number;
  /** Height in CSS pixels; a negative height draws as `0`. */
  height: number;
}

/** Options for `renderChartSvg`. */
export interface ChartSvgOptions {
  /** Document that owns the new elements; the global `document` by default. */
  document?: Document;
  /**
   * The workbook theme's colors, which the chart's automatic and theme
   * colors follow; without them, Excel's default Office theme.
   */
  themeColors?: WorkbookThemeColors;
  /**
   * CSS pixels at the chart's top and bottom edges that the host covers with
   * its own controls, such as a PivotChart's field buttons. The title, the
   * legend and the plot are laid out clear of them, as Excel lays a
   * PivotChart out around its field buttons.
   */
  reserve?: ChartEdgeReserve;
}
