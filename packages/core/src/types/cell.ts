// Cell value, style, format, and column contracts for @sheetwrite/core.
// No runtime values live here.

import type { Range } from "./coordinates.js";

/**
 * Horizontal text alignment supported by cell styles, as Excel's Format
 * Cells › Alignment › Horizontal list: `left`, `center` and `right`; `fill`
 * repeats the text across the cell; `justify` wraps the text and spreads each
 * line but the last to both edges; `centerAcrossSelection` centers the text
 * over the empty cells to its right that have this alignment too;
 * `distributed` wraps the text and spreads every line to both edges.
 */
export type CellAlign =
  | "left"
  | "center"
  | "right"
  | "fill"
  | "justify"
  | "centerAcrossSelection"
  | "distributed";

/**
 * Vertical text placement within a cell's height. `justify` wraps the text
 * and spreads its lines from the top edge to the bottom one; `distributed`
 * spreads them evenly, with the same space above, between and below.
 */
export type CellVerticalAlign = "top" | "middle" | "bottom" | "justify" | "distributed";

/**
 * Orientation of cell text: degrees counterclockwise from -90 to 90 (Excel's
 * Format Cells › Alignment › Orientation), or `"vertical"` for letters
 * stacked from top to bottom (Excel's Vertical Text).
 */
export type CellTextRotation = number | "vertical";

/** Visual border applied to one or more sides of a cell. */
export interface CellBorder {
  /** hex color, e.g. "#111111" */
  color?: string;
  /** Line width in CSS pixels; defaults to 1. */
  width?: number;
  /** Line pattern; defaults to `"solid"`. */
  style?: "solid" | "dashed" | "dotted";
}

/**
 * The line of Excel's diagonal borders (Format Cells › Border › the two
 * diagonal buttons). Excel keeps one diagonal line style for both diagonals.
 */
export interface CellDiagonalBorder extends CellBorder {
  /** Draws the line from the bottom-left corner to the top-right corner. */
  up?: boolean;
  /** Draws the line from the top-left corner to the bottom-right corner. */
  down?: boolean;
}

/** Per-side borders; `all` applies to any side not given its own border. */
export interface CellBorders {
  /** Border for every side that has no border of its own. */
  all?: CellBorder;
  /** Border of the top edge; it overrides `all` there. */
  top?: CellBorder;
  /** Border of the right edge; it overrides `all` there. */
  right?: CellBorder;
  /** Border of the bottom edge; it overrides `all` there. */
  bottom?: CellBorder;
  /** Border of the left edge; it overrides `all` there. */
  left?: CellBorder;
  /** Diagonal lines across the cell; `all` does not apply to them. */
  diagonal?: CellDiagonalBorder;
}

/**
 * Excel's Format Cells › Font › Underline styles besides Single (`true`).
 * Accounting underlines run the width of the cell, below the text.
 */
export type CellUnderline = "double" | "singleAccounting" | "doubleAccounting";

/**
 * Excel's Format Cells › Fill › Pattern Style, by its XLSX name: the grays
 * (`darkGray` is 75 %, `mediumGray` 50 %, `lightGray` 25 %, `gray125` 12.5 %
 * and `gray0625` 6.25 %), then the stripes, crosshatches and trellises.
 */
export type CellPatternStyle =
  | "darkGray"
  | "mediumGray"
  | "lightGray"
  | "gray125"
  | "gray0625"
  | "darkHorizontal"
  | "darkVertical"
  | "darkDown"
  | "darkUp"
  | "darkGrid"
  | "darkTrellis"
  | "lightHorizontal"
  | "lightVertical"
  | "lightDown"
  | "lightUp"
  | "lightGrid"
  | "lightTrellis";

/** One color of a gradient fill, at a position along it. */
export interface CellGradientStop {
  /** Where the color sits, from 0 (the start) to 1 (the end). */
  position: number;
  /** hex color, e.g. "#4472c4" */
  color: string;
}

/**
 * Excel's Format Cells › Fill › Fill Effects gradient. A `linear` gradient
 * runs at `degree`; a `path` gradient runs from its inner rectangle (`left`,
 * `right`, `top` and `bottom`) out to the cell's edges.
 */
export interface CellGradientFill {
  /** `linear` (the default) or `path`. */
  type?: "linear" | "path";
  /** Angle of a linear gradient in degrees, clockwise from left to right; defaults to 0. */
  degree?: number;
  /** Left edge of a path gradient's inner rectangle, from 0 (the cell's left edge) to 1 (its right edge); defaults to 0. */
  left?: number;
  /** Right edge of a path gradient's inner rectangle, from 0 (the cell's left edge) to 1 (its right edge); defaults to 0. */
  right?: number;
  /** Top edge of a path gradient's inner rectangle, from 0 (the cell's top edge) to 1 (its bottom edge); defaults to 0. */
  top?: number;
  /** Bottom edge of a path gradient's inner rectangle, from 0 (the cell's top edge) to 1 (its bottom edge); defaults to 0. */
  bottom?: number;
  /** The gradient's colors in position order; 1 to 16 stops. */
  stops: CellGradientStop[];
}

/** Serializable formatting applied to a cell or used as a column default. */
export interface CellStyle {
  /** Uses the bold variant of the theme font. */
  bold?: boolean;
  /** Uses the italic variant of the theme font. */
  italic?: boolean;
  /**
   * Draws a line beneath the text: `true` is Excel's Single underline; the
   * other Excel underlines are named.
   */
  underline?: boolean | CellUnderline;
  /** Draws a line through each rendered text run. */
  strikethrough?: boolean;
  /** Font size in unzoomed CSS pixels; zoom is applied during painting. */
  fontSize?: number;
  /**
   * Font family name, e.g. "Calibri". The theme font family stays the fallback,
   * so a font the browser lacks renders in the theme font. Letters, digits,
   * spaces, `.`, `_` and `-` only; at most 128 characters.
   */
  fontFamily?: string;
  /** hex color, e.g. "#111111" */
  color?: string;
  /** hex color, e.g. "#ffffff"; with a pattern, the color under it */
  backgroundColor?: string;
  /** Pattern drawn in `patternColor` over `backgroundColor`. */
  patternStyle?: CellPatternStyle;
  /** hex color of `patternStyle`; absent draws it black, as Excel's Automatic. */
  patternColor?: string;
  /** Gradient that fills the cell in place of its background color and pattern. */
  gradientFill?: CellGradientFill;
  /** Horizontal placement of cell text within its column. */
  align?: CellAlign;
  /** Vertical placement of cell text; omitted keeps text centered. */
  verticalAlign?: CellVerticalAlign;
  /**
   * Indent level of left-aligned, right-aligned or distributed text, 0 to
   * 250, as Excel's Format Cells › Alignment › Indent sets it; each level
   * moves the text about one character width from its edge.
   */
  indent?: number;
  /**
   * Shrinks the font of text wider than the cell until it fits, as Excel's
   * Shrink to fit does. It applies only to text that does not wrap.
   */
  shrinkToFit?: boolean;
  /** Text orientation: an angle from -90 to 90 degrees, or stacked letters. */
  textRotation?: CellTextRotation;
  /**
   * Excel number-format code for this cell, e.g. "0.00%". Overrides the
   * column's `numberFormat`; at most 255 characters.
   */
  numberFormat?: string;
  /** Wraps text within the cell width; row auto-fit accounts for the resulting line count. */
  wrap?: boolean;
  /** Border overrides for the cell's individual sides. */
  border?: CellBorders;
  /**
   * The cell shows nothing of its column's `cellStyle`, so what this style leaves out has its
   * default: no fill in a filled column, for example. An imported Excel cell has it where its
   * format lacks something of its column's.
   */
  ignoresColumn?: boolean;
}

/**
 * Where a link goes: a browser-safe URL, or a range in this workbook that follows
 * its cells. A link is `broken` once the cells it went to have been deleted.
 */
export type HyperlinkTarget =
  | { kind: "external"; url: string }
  | { kind: "internal"; range: Range }
  | { kind: "broken" };

/** Bounded serializable hyperlink metadata applied to one cell or range. */
export interface CellHyperlink {
  /** Stable identity used by operations, history, and collaboration rebase. */
  id: string;
  /**
   * Cells the link is attached to: 1 to 1,024 ranges that don't overlap. They
   * follow their cells, so moving a part of them away leaves several.
   */
  ranges: Range[];
  /** Where the link goes: a URL, or a range in this workbook. */
  target: HyperlinkTarget;
  /** Optional accessible/OOXML display label; the cell value is still what counts. */
  display?: string;
}

/**
 * A comparison operand: a number, or a formula with its leading `=`, such as
 * `"=$B$1"` or `'="North"'`. A formula is relative to the top-left cell of
 * the rule's range, as in Excel.
 */
export type ConditionalOperand = number | string;

/** A date range relative to today, as Excel's "A Date Occurring" rule names it. */
export type ConditionalDatePeriod =
  | "yesterday"
  | "today"
  | "tomorrow"
  | "last7Days"
  | "lastWeek"
  | "thisWeek"
  | "nextWeek"
  | "lastMonth"
  | "thisMonth"
  | "nextMonth";

/**
 * Where a point of a colour scale, data bar or icon set sits among the
 * numbers of the rule's range.
 *
 * - `min` and `max`: the lowest and highest number.
 * - `autoMin` and `autoMax` (data bars): the lowest number or 0, whichever
 *   is lower, and the highest number or 0, whichever is higher.
 * - `number`: `value` itself.
 * - `percent`: `value` percent of the way from the lowest to the highest number.
 * - `percentile`: the `value`th percentile of the numbers (PERCENTILE.INC).
 * - `formula`: the result of the formula in `value`.
 */
export interface ConditionalThreshold {
  type: "min" | "max" | "autoMin" | "autoMax" | "number" | "percent" | "percentile" | "formula";
  /**
   * A number, or a formula with its leading `=`, read at the top-left cell
   * of the rule's range. Required for every type but `min`, `max`,
   * `autoMin` and `autoMax`.
   */
  value?: ConditionalOperand;
}

/** A point of a colour scale: a threshold and the colour cells at it take. */
export interface ConditionalColorPoint extends ConditionalThreshold {
  /** Hex colour, e.g. `"#F8696B"`. */
  color: string;
}

/**
 * An Excel icon set. The digit is the number of icons; `index` 0 of a set
 * is its icon for the lowest values (the red arrow of `3Arrows`).
 */
export type ConditionalIconSetName =
  | "3Arrows"
  | "3ArrowsGray"
  | "3Flags"
  | "3TrafficLights1"
  | "3TrafficLights2"
  | "3Signs"
  | "3Symbols"
  | "3Symbols2"
  | "3Stars"
  | "3Triangles"
  | "4Arrows"
  | "4ArrowsGray"
  | "4RedToBlack"
  | "4Rating"
  | "4TrafficLights"
  | "5Arrows"
  | "5ArrowsGray"
  | "5Rating"
  | "5Quarters"
  | "5Boxes";

/** One icon of an icon set. */
export interface ConditionalIcon {
  set: ConditionalIconSetName;
  /** Position in the set, 0 being the icon for the lowest values. */
  index: number;
}

/**
 * Where an icon's band starts. A number at the threshold takes the icon
 * with `">="` (the default) and the icon below it with `">"`.
 */
export interface ConditionalIconThreshold extends ConditionalThreshold {
  operator?: ">=" | ">";
}

/** Predicate used to decide whether a conditional format applies. */
export type ConditionalFormatPredicate =
  | { kind: "greaterThan"; value: number }
  | { kind: "lessThan"; value: number }
  | { kind: "equal"; value: CellScalar }
  | { kind: "contains"; text: string; matchCase?: boolean }
  /** Boolean formula anchored at the rule range's top-left; relative A1 refs shift per cell. */
  | { kind: "formula"; source: string }
  /**
   * Excel's "Cell Value" rule, with Excel's comparison: text is greater
   * than any number, a blank cell is 0 against a number, and text compares
   * without regard to case. `between` includes both bounds, in either order.
   */
  | {
      kind: "compare";
      operator: "between" | "notBetween";
      min: ConditionalOperand;
      max: ConditionalOperand;
    }
  | {
      kind: "compare";
      operator:
        | "equal"
        | "notEqual"
        | "greaterThan"
        | "lessThan"
        | "greaterThanOrEqual"
        | "lessThanOrEqual";
      value: ConditionalOperand;
    }
  /**
   * Excel's "Specific Text" rule: the cell's text (a number's as written)
   * lacks, begins or ends with `text`, without regard to case. The
   * `contains` kind is its "containing" form.
   */
  | { kind: "text"; operator: "notContains" | "beginsWith" | "endsWith"; text: string }
  /** Cells that are not blank and not only spaces. */
  | { kind: "noBlanks" }
  /** Cells that show an error. */
  | { kind: "errors" }
  /** Cells that show no error. */
  | { kind: "noErrors" }
  /** Excel's "A Date Occurring": a date (with any time) in `period`, counted from today. */
  | { kind: "date"; period: ConditionalDatePeriod }
  /**
   * Excel's Top/Bottom rule: numbers among the `rank` highest (lowest with
   * `bottom`), or among `rank` percent of the range's numbers with
   * `percent`. Ties of the last one count. `rank` is 1 to 1,000, or 1 to 100
   * with `percent`.
   */
  | { kind: "top"; rank: number; percent?: boolean; bottom?: boolean }
  /**
   * Excel's Above/Below Average rule over the range's numbers. `orEqual`
   * includes the average itself; `stdDev` (1, 2 or 3) moves the bound that
   * many sample standard deviations away from it.
   */
  | { kind: "average"; below?: boolean; orEqual?: boolean; stdDev?: number }
  /** Values that occur more than once in the range, text compared without regard to case. */
  | { kind: "duplicates" }
  /** Values that occur once in the range. */
  | { kind: "unique" }
  /**
   * A two- or three-colour scale: each number cell takes the colour
   * between the points it falls between. Lower points come first.
   */
  | { kind: "colorScale"; points: ConditionalColorPoint[] }
  /** A bar in each number cell, as long as the number is far from `min` towards `max`. */
  | {
      kind: "dataBar";
      min: ConditionalThreshold;
      max: ConditionalThreshold;
      /** Hex colour of bars for positive numbers. */
      color: string;
      /** Fades the bar to white towards its end; defaults to `true`. */
      gradient?: boolean;
      /** Hex colour of a border around positive bars; omitted draws none. */
      borderColor?: string;
      /** Hex colour of bars for negative numbers; defaults to `"#FF0000"`. */
      negativeColor?: string;
      /** Hex colour of a border around negative bars; omitted uses `borderColor`'s presence with `negativeColor`. */
      negativeBorderColor?: string;
      /** Hex colour of the axis between negative and positive bars; defaults to `"#000000"`. */
      axisColor?: string;
      /**
       * Where negative bars meet positive ones: `automatic` (the default)
       * places the axis by the share of negative numbers, `middle` at the
       * cell's middle, and `none` draws every bar from the cell's edge.
       */
      axisPosition?: "automatic" | "middle" | "none";
      /** Defaults to `leftToRight`. */
      direction?: "leftToRight" | "rightToLeft";
      /** Shortest bar, as a percent of the cell's width; defaults to 0. */
      minLength?: number;
      /** Longest bar, as a percent of the cell's width; defaults to 100. */
      maxLength?: number;
      /** `false` hides the cell's value and shows the bar alone. */
      showValue?: boolean;
    }
  /** An icon in each number cell, chosen by the band of thresholds its number falls in. */
  | {
      kind: "iconSet";
      icons: ConditionalIconSetName;
      /**
       * One per icon, lowest band first. The first entry starts the lowest
       * band, which takes every number below the second, so it is not compared.
       */
      thresholds: ConditionalIconThreshold[];
      /** Gives the lowest band the highest icon, and so on. */
      reverse?: boolean;
      /** `false` hides the cell's value and shows the icon alone. */
      showValue?: boolean;
      /** Icons per band, lowest first, in place of the set's own; `null` shows none. */
      customIcons?: (ConditionalIcon | null)[];
    };

/** Ordered condition and style applied to a cell range. */
export interface ConditionalFormatRule {
  /**
   * Cells the rule is tested on: its first area. Its formulas are written
   * for this range's top-left cell.
   */
  range: Range;
  /**
   * Further areas the rule covers, after `range`, as Excel's Applies to
   * (`sqref`) lists several, all on `range`'s sheet. A rule that reads its
   * cells (top/bottom, average, duplicate and unique, colour scale, data
   * bar, icon set) reads every area together.
   */
  ranges?: Range[];
  /** The test a cell's value must pass for `style` to apply. */
  when: ConditionalFormatPredicate;
  /**
   * Style merged over a matching cell's own style. Colour scales, data bars
   * and icon sets draw themselves and take `{}`.
   */
  style: CellStyle;
  /** Stop evaluating lower-precedence rules for a cell when this rule matches. */
  stopIfTrue?: boolean;
}

/**
 * How a column's cells are typed, parsed, and rendered. `general` works as
 * Excel's General format (a typed number, percentage, amount, date or time
 * becomes a number, and the cell gets the format that shows it as typed),
 * `text` is verbatim, `number` uses its `numberFormat`, `date` is an
 * Excel-style serial (see `date-serial.ts`) rendered by a date `numberFormat`,
 * and `currency` is a plain number rendered by a currency `numberFormat` (e.g.
 * `$#,##0.00`). The columns Sheetwrite makes itself, in new sheets and XLSX
 * imports, are `general`.
 */
export type CellFormat = "general" | "text" | "number" | "date" | "currency";

/** A single value that can be displayed directly. */
export type CellScalar = string | number | boolean | null;

/**
 * An error constant a user can type into a cell, as in Excel: `#NULL!`,
 * `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!`, `#N/A`, `#SPILL!`,
 * `#CALC!` or `#GETTING_DATA`.
 */
export type CellErrorCode =
  | "#NULL!"
  | "#DIV/0!"
  | "#VALUE!"
  | "#REF!"
  | "#NAME?"
  | "#NUM!"
  | "#N/A"
  | "#SPILL!"
  | "#CALC!"
  | "#GETTING_DATA";

/**
 * A cell's persisted input: a literal, an error constant or a formula. An
 * error constant is an error value, as a typed `#N/A` is in Excel; text that
 * reads `#N/A` is a literal. To show another cell's value, write a formula
 * that names it, such as `=Data!A1`.
 */
export type CellValue =
  | { kind: "literal"; value: CellScalar }
  | { kind: "error"; error: CellErrorCode }
  | { kind: "formula"; src: string };

/** What a column's cells look like where their own style says nothing. */
export interface ColumnCellStyle extends Omit<CellStyle, "numberFormat" | "ignoresColumn"> {
  /** Not here: a column's number format is `Column.numberFormat`. */
  numberFormat?: never;
  /** Not here: only a cell can ignore its column. */
  ignoresColumn?: never;
}

/** Schema and default presentation for one workbook column. */
export interface Column {
  /** The column's name in your data and datasource: not empty, and unique on the sheet. */
  key: string;
  /** The column's title in table exports and in the data-grid presentation. */
  header: string;
  /** Width in CSS pixels, before zoom. */
  width: number;
  /** How the column reads what users type, and how it shows values without a format of their own. */
  type: CellFormat;
  /** Excel number-format code, e.g. "#,##0.00", of the cells without one of their own. */
  numberFormat?: string;
  /** Explicit BCP 47 locale for separators; omitted keeps the deterministic default. */
  numberLocale?: string;
  /** Overrides theme styling for the painted column header. */
  headerStyle?: CellStyle;
  /** Base style merged beneath each cell's own style. */
  cellStyle?: ColumnCellStyle;
  /** Set to `false` to exclude the column from the live view and table exports. */
  visible?: boolean;
  /** Name of a registered custom cell renderer (see `Grid.defineCellRenderer`). */
  renderer?: string;
  /** Name of a registered custom editor (see `GridOptions.editors`). */
  editor?: string;
}

/**
 * One column's filter predicate. All active column filters AND together;
 * matching is against the cell's resolved value (text or number).
 */
export type ColumnFilter =
  | { kind: "values"; values: readonly CellScalar[] }
  | { kind: "contains"; text: string; matchCase?: boolean }
  | { kind: "compare"; op: "gt" | "gte" | "lt" | "lte" | "eq" | "neq"; value: number }
  | { kind: "empty" }
  | { kind: "nonEmpty" }
  | CustomColumnFilter
  | { kind: "dynamic"; type: DynamicDateFilter };

/**
 * An Excel Date Filter that needs no value. It picks dates relative to today,
 * as the computer's clock gives it when the filter applies (`today`,
 * `thisMonth`, `lastQuarter`, `yearToDate` and the others), or the dates in a
 * quarter (`Q1` to `Q4`) or month (`M1` to `M12`) of any year, as All Dates in
 * the Period. Weeks start on Sunday. The names are those of Excel's XLSX
 * `dynamicFilter`.
 */
export type DynamicDateFilter =
  | "tomorrow"
  | "today"
  | "yesterday"
  | "nextWeek"
  | "thisWeek"
  | "lastWeek"
  | "nextMonth"
  | "thisMonth"
  | "lastMonth"
  | "nextQuarter"
  | "thisQuarter"
  | "lastQuarter"
  | "nextYear"
  | "thisYear"
  | "lastYear"
  | "yearToDate"
  | "Q1"
  | "Q2"
  | "Q3"
  | "Q4"
  | "M1"
  | "M2"
  | "M3"
  | "M4"
  | "M5"
  | "M6"
  | "M7"
  | "M8"
  | "M9"
  | "M10"
  | "M11"
  | "M12";

/**
 * Excel's custom AutoFilter: one or two conditions joined by AND or OR. A
 * condition matches as a COUNTIF criterion does: text compares without case,
 * and `*` and `?` in text are wildcards (`~` escapes them).
 */
export interface CustomColumnFilter {
  kind: "custom";
  /** How the two conditions combine; ignored with one condition. */
  join: "and" | "or";
  conditions: readonly [FilterCondition] | readonly [FilterCondition, FilterCondition];
}

/** One condition of a {@link CustomColumnFilter}. */
export interface FilterCondition {
  /**
   * The comparison. `beginsWith`, `endsWith`, `contains` and `notContains`
   * take text; the others take a number (a date is its serial) or text.
   */
  op:
    | "eq"
    | "neq"
    | "gt"
    | "gte"
    | "lt"
    | "lte"
    | "beginsWith"
    | "endsWith"
    | "contains"
    | "notContains";
  value: number | string;
}
