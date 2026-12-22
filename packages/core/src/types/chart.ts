import type { CellScalar } from "./cell.js";
import type { Range, SheetId } from "./coordinates.js";

/** Chart families that the document model supports. */
export type ChartKind =
  | "column"
  | "bar"
  | "line"
  | "area"
  | "pie"
  | "doughnut"
  | "scatter"
  | "radar";

/** The cells a chart reads, or `"#REF!"` once they are deleted, so the chart never silently reads other cells. */
export type ChartRange = Range | "#REF!";

/**
 * Points a series holds itself, with no cells behind them, as Excel's Select
 * Data holds the array constant `={1,2,3}`. A null point is a gap.
 */
export type ChartLiteral = readonly (number | string | null)[];

/** Where a series's values or categories come from: cells, or points of its own. */
export type ChartSource = ChartRange | ChartLiteral;

/** Position in worksheet coordinates; dimensions and offsets use CSS pixels. */
export interface ChartAnchor {
  /** 0-based row of the cell that holds the top-left corner. */
  row: number;
  /** 0-based column of the cell that holds the top-left corner. */
  col: number;
  /** Distance from that cell's left edge to the chart's left edge, in CSS pixels; 0 or more. */
  offsetX: number;
  /** Distance from that cell's top edge to the chart's top edge, in CSS pixels; 0 or more. */
  offsetY: number;
  /** Width of the chart in CSS pixels; more than 0. */
  width: number;
  /** Height of the chart in CSS pixels; more than 0. */
  height: number;
}

/**
 * A color: `#rrggbb`, or a theme color `accent1` to `accent6`, which follows
 * the theme as Excel's Theme Colors do.
 */
export type ChartColor = string;

/** Excel's Format pane › Line › Dash type, from Solid to Long Dash Dot Dot. */
export type ChartDash =
  | "solid"
  | "roundDot"
  | "squareDot"
  | "dash"
  | "dashDot"
  | "longDash"
  | "longDashDot"
  | "longDashDotDot";

/** Format pane › Line › Cap type. */
export type ChartLineCap = "flat" | "square" | "round";

/** Format pane › Line › Join type. */
export type ChartLineJoin = "round" | "bevel" | "miter";

/** Format pane › Line › Compound type: Simple, Double, Thick Thin, Thin Thick or Triple. */
export type ChartLineCompound = "single" | "double" | "thickThin" | "thinThick" | "triple";

/** Format pane › Border (or Line). Absent fields are Automatic. */
export interface ChartLine {
  /** Solid line color; `"none"` is No line. */
  color?: ChartColor | "none";
  /** Width in points, from 0 to 1584. */
  width?: number;
  /** Dash type. */
  dash?: ChartDash;
  /** Cap type. */
  cap?: ChartLineCap;
  /** Join type. */
  join?: ChartLineJoin;
  /** Compound type. */
  compound?: ChartLineCompound;
}

/** Format pane › Fill and Border of an area: the chart area, the plot area or a series. */
export interface ChartShape {
  /** Solid fill color; `"none"` is No fill; absent is Automatic. */
  fill?: ChartColor | "none";
  /** The border, or the line of a line or scatter series. */
  line?: ChartLine;
}

/** Format Data Series › Marker › Marker Options › Built-in Type, or `none`. */
export type ChartMarkerSymbol =
  | "none"
  | "circle"
  | "square"
  | "diamond"
  | "triangle"
  | "x"
  | "star"
  | "dash"
  | "dot"
  | "plus";

/** The markers of a line or scatter series; absent fields are Automatic. */
export interface ChartMarker {
  symbol?: ChartMarkerSymbol;
  /** Size in points, a whole number from 2 to 72. */
  size?: number;
  /** Marker › Fill: a solid color, or `"none"` for No fill; absent is Automatic. */
  fill?: ChartColor | "none";
  /** Marker › Border; absent is Automatic, the series color at 0.75 pt. */
  line?: ChartLine;
}

/**
 * The font of a chart element's text, as Home › Font sets it on a selected
 * element (XLSX `c:txPr`). Absent fields come from the chart's own text, then
 * from Excel's defaults: 9 pt grey text, a 14 pt title and 10 pt axis titles.
 */
export interface ChartText {
  /** Font Size in points, 1 to 400. */
  size?: number;
  /** Font Color. */
  color?: ChartColor;
  bold?: boolean;
  italic?: boolean;
}

/**
 * Format Data Labels › Label Position. Columns and bars take `center`,
 * `insideEnd`, `insideBase` and `outsideEnd`; lines and scatter `center`,
 * `left`, `right`, `above` and `below`; pies `center`, `insideEnd`,
 * `outsideEnd` and `bestFit`. Another kind draws its default position.
 */
export type ChartLabelPosition =
  | "center"
  | "insideEnd"
  | "insideBase"
  | "outsideEnd"
  | "left"
  | "right"
  | "above"
  | "below"
  | "bestFit";

/** Data labels: Format Data Labels › Label Options. A label shows each `true` part. */
export interface ChartDataLabels {
  /** Value. */
  value?: boolean;
  /** Category Name. */
  category?: boolean;
  /** Series Name. */
  seriesName?: boolean;
  /** Percentage; pie and doughnut charts only. */
  percent?: boolean;
  /** Label Position; absent is the kind's default. */
  position?: ChartLabelPosition;
  /** Number format code; absent is Linked to source. */
  numberFormat?: string;
  /** The labels' font. */
  text?: ChartText;
}

/**
 * Chart Elements › Data Table: the plotted values in a table under the plot
 * area, a column per category and a row per series, as Excel draws it. The
 * table's first row names the categories in place of the category axis
 * labels. Absent borders are drawn, as Excel's default table has them all.
 */
export interface ChartDataTable {
  /** Show each series' legend key before its name: With Legend Keys. Absent shows none. */
  legendKeys?: boolean;
  /** Format Data Table › Horizontal: lines between the rows. */
  horizontalBorders?: boolean;
  /** Format Data Table › Vertical: lines between the columns. */
  verticalBorders?: boolean;
  /** Format Data Table › Outline: the line around the table. */
  outline?: boolean;
}

/** Format Axis › Axis Options, and the axis's gridlines. Absent fields are Automatic. */
export interface ChartAxis {
  /** Bounds › Minimum, on a value axis. */
  min?: number;
  /** Bounds › Maximum, on a value axis; more than `min`. */
  max?: number;
  /** Units › Major, on a value axis; more than 0. */
  majorUnit?: number;
  /** Number › Format Code; absent is Linked to source. */
  numberFormat?: string;
  /** Major gridlines; absent draws them on the value axis only. */
  majorGridlines?: boolean;
  /** Minor gridlines; absent draws none. */
  minorGridlines?: boolean;
  /**
   * Axis Options › Categories in reverse order, on a category axis: the first
   * category sits at the far end, and the value axis crosses at that end
   * too, so it moves to the top of a bar chart or the right of a column chart.
   */
  reverse?: boolean;
  /**
   * Chart Elements › Axes cleared for this axis (XLSX `c:delete`): no labels
   * and no axis line; gridlines stay as they are set.
   */
  hidden?: boolean;
  /**
   * Axis Options › Axis position › On tick marks, on the category axis of a
   * line or area chart: the first and last points sit on the plot's edges.
   * Absent is Excel's default: on tick marks for area charts, between them
   * for line charts.
   */
  onTickMarks?: boolean;
  /**
   * Axis Options › Axis Type of a category axis: `text` spaces the categories
   * evenly, `date` places them by date. Absent is Automatic, a date axis when
   * every category is a date, as in Excel.
   */
  type?: "text" | "date";
  /**
   * Format Axis › Labels › Label Position: `low` puts the labels at the low
   * end of the axis this one crosses (left of a bar chart's plot, under a
   * column chart's), `high` at its high end (right of the plot, or over it),
   * and `none` draws no labels but keeps the axis line. Absent is Next to
   * Axis: category labels follow the axis line where it crosses zero. XLSX
   * `c:tickLblPos`.
   */
  labelPosition?: "low" | "high" | "none";
  /** The font of the axis labels. */
  text?: ChartText;
}

/**
 * Chart Design › Change Colors. Absent is Colorful Palette 1, the theme's
 * colors in order. Colorful Palette 2 uses Accent 1, 3 and 5, Palette 3
 * Accent 2, 4 and 6, and Palette 4 Accent 6, 5 and 4. Monochromatic
 * Palettes 1 to 6 run from dark to light shades of Accent 1 to 6, Palette 7
 * through tints of the text color, and Palettes 8 to 13 from light to dark
 * shades of Accent 1 to 6.
 */
export type ChartColors =
  | "colorful2"
  | "colorful3"
  | "colorful4"
  | "monochromatic1"
  | "monochromatic2"
  | "monochromatic3"
  | "monochromatic4"
  | "monochromatic5"
  | "monochromatic6"
  | "monochromatic7"
  | "monochromatic8"
  | "monochromatic9"
  | "monochromatic10"
  | "monochromatic11"
  | "monochromatic12"
  | "monochromatic13";

/** How one series is drawn, apart from where its data comes from. */
export interface ChartSeriesFormat extends ChartShape {
  /** Markers of a line or scatter series. */
  marker?: ChartMarker;
  /**
   * Format Data Series › Line › Smoothed line, on a line or scatter series:
   * the line runs in curves through its points.
   */
  smooth?: boolean;
  /** This series's data labels; they replace the chart's `dataLabels`. */
  dataLabels?: ChartDataLabels;
  /**
   * Change Chart Type › Combo: this series's own chart type in a column, line
   * or area chart, so the chart combines columns, lines and areas. Absent is
   * the chart's `kind` and `grouping`. Other kinds ignore it. A line series
   * with a `marker` is Line with Markers.
   */
  kind?: "column" | "line" | "area";
  /**
   * The Stacked or 100% Stacked type of a series with its own `kind`; absent
   * is Clustered Column, Line or Area. The series of one kind on one axis
   * form one plot, as Excel's chart groups do, and share its first series's
   * grouping.
   */
  grouping?: "stacked" | "percentStacked";
  /**
   * Change Chart Type › Combo › Secondary Axis, or Format Data Series › Series
   * Options › Plot Series On › Secondary Axis: the series reads its values on
   * a second value axis at the right of a column, line or area chart.
   */
  secondaryAxis?: boolean;
}

/**
 * One series of a chart: its values, and optionally its name, category labels
 * and format. Sources are read in row-major order.
 */
export interface ChartSeries extends ChartSeriesFormat {
  /** Name shown in the legend; it wins over `nameRange`. */
  name?: string;
  /** Cell that holds the name; only its top-left cell is read. */
  nameRange?: ChartRange;
  /** Cells that hold the values to plot, or the values themselves. */
  values: ChartSource;
  /**
   * Cells that hold the category labels, or the labels themselves; several
   * columns or rows give levels of labels.
   */
  categories?: ChartSource;
}

/**
 * The own format of one series of a chart over a pivot. It follows its item
 * and value field through sorting, filters and new items, as Excel's fills do.
 */
export interface ChartPivotSeries extends ChartSeriesFormat {
  /**
   * The items of the pivot's column fields that the series shows, outermost
   * first, `null` for "(blank)". Absent when the pivot has no column field.
   */
  items?: CellScalar[];
  /** The position of the series's value field in the pivot's `values`. */
  value: number;
}

/** Persisted chart definition; IDs are unique within the owning sheet. */
export interface ChartDefinition {
  /** Stable ID, unique on the sheet. */
  id: string;
  /** The chart type, such as `column` or `line`. */
  kind: ChartKind;
  /** Text above the chart; `undefined` shows no title. */
  title?: string;
  /**
   * Axis titles and the category label layout; `undefined` shows no axis
   * titles and one row of labels per category level.
   */
  axes?: {
    xTitle?: string;
    yTitle?: string;
    /**
     * `false` draws all category levels in one row, each label the texts of
     * its levels from the outside in, as Excel does when Format Axis ›
     * Multi-level Category Labels is cleared. Absent or `true` draws one row
     * of labels per level.
     */
    multiLevelLabels?: boolean;
    /** The horizontal axis: the category axis, or the value axis of a bar chart. */
    x?: ChartAxis;
    /** The vertical axis: the value axis, or the category axis of a bar chart. */
    y?: ChartAxis;
    /**
     * The secondary vertical axis of a combo chart: the value axis of the
     * series on the secondary axis, at the right of the plot.
     */
    y2?: ChartAxis;
    /**
     * The secondary horizontal axis of a combo chart, a category axis over the
     * plot. Excel deletes it until Chart Elements › Axes › Secondary
     * Horizontal is checked, so it draws only with `hidden: false`.
     */
    x2?: ChartAxis;
    /** The title of the secondary vertical axis, at the right. */
    y2Title?: string;
    /** The title of the secondary horizontal axis, over the plot. */
    x2Title?: string;
  };
  /** Data labels of every series; absent shows none. */
  dataLabels?: ChartDataLabels;
  /** Chart Design › Change Colors: the automatic series colors. */
  colors?: ChartColors;
  /**
   * Chart Design › Chart Styles: the ID of the chart's Office chart style,
   * such as 201, as the `id` of its Chart Style part (MS-ODRAWXML). XLSX keeps
   * it as it is.
   */
  style?: number;
  /** The chart's ECMA-376 `c:style`, 1 to 48, which XLSX keeps as it is. */
  legacyStyle?: number;
  /** The font of every text in the chart, as Home › Font sets it on the chart area. */
  text?: ChartText;
  /** The chart title's font. */
  titleText?: ChartText;
  /** The legend's font. */
  legendText?: ChartText;
  /** Format Chart Area: the fill and border behind the whole chart. */
  chartArea?: ChartShape;
  /** Format Plot Area: the fill and border behind the plotted data. */
  plotArea?: ChartShape;
  /** Legend position; `undefined` lets the renderer use its default position. `topRight` is Top Right. */
  legend?: "none" | "top" | "right" | "bottom" | "left" | "topRight";
  /**
   * Format Legend › Show the legend without overlapping the chart, cleared:
   * the legend sits over the plot area, which keeps its full size.
   */
  legendOverlay?: boolean;
  /**
   * Legend entries deleted, as Excel deletes a selected entry: series
   * indices, or slice indices on a pie or doughnut, ascending.
   */
  deletedLegendEntries?: number[];
  /**
   * Format Data Series › Series Options › Gap Width of a column or bar chart:
   * the gap between category groups, 0 to 500% of a bar's width. Absent is
   * Excel's 219%, or 150% on a stacked chart.
   */
  gapWidth?: number;
  /**
   * Format Data Series › Series Options › Series Overlap of a column or bar
   * chart, -100 to 100% of a bar's width. Absent is Excel's -27%, or 100% on
   * a stacked chart, whose bars sit on each other.
   */
  overlap?: number;
  /**
   * The Stacked and 100% Stacked types of a column, bar, line or area chart
   * (XLSX `c:grouping`): each series stacks on the ones before it, and
   * `percentStacked` scales each category to 100%. Absent is Clustered, or
   * a plain line or area. Other kinds ignore it.
   */
  grouping?: "stacked" | "percentStacked";
  /**
   * Format Data Series › Series Options › Doughnut Hole Size of a doughnut
   * chart, 1 to 90% of its radius. Absent is Excel's 75%.
   */
  holeSize?: number;
  /**
   * Insert › Radar's Filled Radar (XLSX `c:radarStyle val="filled"`): each
   * series of a radar chart a filled shape instead of a line. Other kinds
   * ignore it.
   */
  radarFilled?: boolean;
  /** The data table under the plot area; column, bar, line and area charts only, as in Excel. */
  dataTable?: ChartDataTable;
  /** Where the chart sits on the sheet, and its size. */
  anchor: ChartAnchor;
  /** The data series, in drawing order; empty when `pivot` is set. */
  series: ChartSeries[];
  /**
   * The ID of a pivot on any sheet whose result the chart shows. On a
   * dashboard it is one of the dashboard's own pivots. It works
   * as an Excel PivotChart does: the leaf row items are the categories, the
   * outer row items are the outer category levels, and each value field (for
   * each column item) is a series. Subtotals and grand totals are never points.
   * `series` is empty then.
   */
  pivot?: string;
  /**
   * The pivot value fields that the chart plots. They are given by position in
   * the pivot's `values`, as the Field List picks a PivotChart's values in
   * Excel. Absent plots every value field. Only valid with `pivot`.
   */
  pivotValues?: number[];
  /**
   * The series with a format of their own, each at most once. The others are
   * drawn in the chart's automatic colors, by their place. An entry whose item
   * the pivot does not show now is kept and has no effect. Only valid with
   * `pivot`.
   */
  pivotSeries?: ChartPivotSeries[];
}

/**
 * One outer level of multi-level category labels. Excel reads these from a
 * category range of several columns (or rows) or the outer row fields of a
 * PivotChart.
 */
export interface ChartCategoryLevel {
  /**
   * One entry per category. A label starts a group that runs to the next
   * label on this level or to the next group on an outer level; `null`
   * continues the group, as a blank cell does in Excel.
   */
  labels: Array<string | number | boolean | null>;
  /** Format code per label, as `categoryFormats`. */
  formats: Array<string | null>;
}

/** Resolved plain data; the renderer does not read cells. Arrays follow source cells in row-major order. */
export interface ChartSeriesView {
  /** The series name: `name`, else the text of `nameRange`, else `Series 1` and so on. */
  name: string;
  /** Numeric cells; text, booleans, errors and empty cells are `null` (a gap). */
  values: Array<number | null>;
  /** The label of each category: the innermost level when the categories have levels. */
  categories: Array<string | number | boolean | null>;
  /** The outer levels of the categories, outermost first; empty when the categories have one level. */
  categoryLevels: ChartCategoryLevel[];
  /** Excel format code per value, as the grid paints it: cell style, then column style, then column format. */
  numberFormats: Array<string | null>;
  /** Format code per category; date categories are serial numbers and need it to show as dates. */
  categoryFormats: Array<string | null>;
  /** BCP 47 locale of the first value column, for separators; `null` keeps the default. */
  numberLocale: string | null;
  /** A source had more than `MAX_CHART_POINTS` cells and its tail was dropped. */
  truncated: boolean;
  /** A source was deleted; that source reads as empty. */
  referenceError: boolean;
}

/** `T` with every property, array and nested object read-only. */
type DeepReadonly<T> = T extends readonly (infer Element)[]
  ? ReadonlyArray<DeepReadonly<Element>>
  : T extends object
    ? { readonly [Key in keyof T]: DeepReadonly<T[Key]> }
    : T;

/**
 * A chart definition that its holder must not modify. A `ChartView` hands out
 * the store's own definition, so it is typed read-only all the way down.
 */
export type ReadonlyChartDefinition = DeepReadonly<ChartDefinition>;

/** Read-only rendering input for one chart, refreshed on chart-change events; development builds freeze it. */
export interface ChartView {
  /**
   * The store's own definition, not a copy. The store replaces a chart when
   * it changes and never writes into one. Development builds freeze it, so a
   * write throws; copy it (for example with `structuredClone`) to edit it.
   */
  chart: ReadonlyChartDefinition;
  /** The resolved data of each series, in drawing order. */
  series: ChartSeriesView[];
}

/** Stable identity of one chart: the sheet that owns it and its ID on that sheet. */
export interface ChartRef {
  /** Stable ID of the sheet that holds the chart. */
  readonly sheet: SheetId;
  /** The chart's `ChartDefinition.id`, unique only on that sheet. */
  readonly id: string;
}

/**
 * Charts whose `ChartView` may differ after one store commit. Emitted at most
 * once per commit, only when `charts` is not empty; each chart appears once.
 * A chart that no longer exists resolves to `null`.
 */
export interface ChartChangeEvent {
  /**
   * Store epoch after the commit. `undefined` when the store sent its change
   * event without an epoch, which a custom `Store` can do, or when the pivot
   * views that charts over pivots read were computed again without a commit.
   */
  readonly epoch: number | undefined;
  /** Charts to resolve again, in commit order of the edits that touched them. */
  readonly charts: readonly ChartRef[];
}

/** Listener for `subscribeChartChanges` and `ChartViewProvider.subscribe`. */
export type ChartChangeListener = (event: ChartChangeEvent) => void;

/** Cached chart views supplied by the optional charts package; renderers do not read cells. */
export interface ChartViewProvider {
  /** Resolve on first access; later accesses use the cached committed view. */
  get(chart: ChartRef): ChartView | null;
  /** Observe invalidation after cached views have been removed. */
  subscribe(listener: ChartChangeListener): () => void;
  /** Stop observing the store and release cached views. */
  dispose(): void;
}

/**
 * Space at a chart's top and bottom edges, in CSS pixels, that core covers
 * with its own controls (a PivotChart's field buttons). A renderer lays the
 * chart out clear of it, as Excel lays a PivotChart out around its buttons.
 */
export interface ChartEdgeReserve {
  readonly top: number;
  readonly bottom: number;
}

/** Draws one chart into a box that core places and sizes. */
export interface MountedChart {
  /** Core calls this after it changes the box size in CSS pixels. */
  resize(width: number, height: number): void;
  /**
   * Core calls this when it draws controls over the chart's edges, and again
   * when they change; a renderer without it draws under them.
   */
  reserve?(edges: ChartEdgeReserve): void;
  /** Core calls this before it removes the chart's box; free what the chart holds. */
  dispose(): void;
}

/** Draws charts into elements that the grid creates and places over the cells. */
export interface ChartRenderer {
  /** `host` is an empty element that core owns, positions and clips. */
  mount(host: HTMLElement, chart: ChartRef, size: { width: number; height: number }): MountedChart;
  /** Core calls this when the grid is destroyed, after every chart is disposed. */
  dispose(): void;
}
