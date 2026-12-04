// Cell value, style, format, and column contracts for @sheetwrite/core.
// No runtime values live here.

import type { CellAddress, Range } from "./coordinates.js";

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
}

/** Browser-safe external target or stable workbook-internal range target. */
export type HyperlinkTarget =
  | { kind: "external"; url: string }
  | { kind: "internal"; range: Range };

/** Bounded serializable hyperlink metadata applied to one cell or range. */
export interface CellHyperlink {
  /** Stable identity used by operations, history, and collaboration rebase. */
  id: string;
  /** Cells the link is attached to. */
  range: Range;
  /** Where the link goes: a URL, or a range in this workbook. */
  target: HyperlinkTarget;
  /** Optional accessible/OOXML display label; cell values remain authoritative. */
  display?: string;
  /** Optional override merged over the deterministic blue/underline link style. */
  style?: CellStyle;
}

/** Predicate used to decide whether a conditional format applies. */
export type ConditionalFormatPredicate =
  | { kind: "greaterThan"; value: number }
  | { kind: "lessThan"; value: number }
  | { kind: "equal"; value: CellScalar }
  | { kind: "contains"; text: string; matchCase?: boolean }
  /** Boolean formula anchored at the rule range's top-left; relative A1 refs shift per cell. */
  | { kind: "formula"; source: string };

/** Ordered condition and style applied to a cell range. */
export interface ConditionalFormatRule {
  /** Cells the rule is tested on. */
  range: Range;
  /** The test a cell's value must pass for `style` to apply. */
  when: ConditionalFormatPredicate;
  /** Style merged over a matching cell's own style. */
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

/** A scalar that can be displayed directly. */
export type CellScalar = string | number | boolean | null;

/**
 * An error constant a user can type into a cell, as in Excel: `#NULL!`,
 * `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!` or `#N/A`.
 */
export type CellErrorCode =
  | "#NULL!"
  | "#DIV/0!"
  | "#VALUE!"
  | "#REF!"
  | "#NAME?"
  | "#NUM!"
  | "#N/A";

/**
 * A cell's persisted input: a literal, an error constant, a cross-reference,
 * or a formula. An error constant is an error value, as a typed `#N/A` is in
 * Excel; text that reads `#N/A` is a literal. References resolve through the
 * store's reference graph; formulas resolve in the WASM calculation engine.
 */
export type CellValue =
  | { kind: "literal"; value: CellScalar }
  | { kind: "error"; error: CellErrorCode }
  | { kind: "ref"; target: CellAddress }
  | { kind: "formula"; src: string };

/** Schema and default presentation for one workbook column. */
export interface Column {
  /** Non-empty key, unique within the sheet, used to map input and datasource values. */
  key: string;
  /** Schema label used by table exports and data-grid presentation headers. */
  header: string;
  /** Unzoomed column width in CSS pixels. */
  width: number;
  /** Controls cell input parsing and default value formatting for this column. */
  type: CellFormat;
  /** Excel number-format code, e.g. "#,##0.00" */
  numberFormat?: string;
  /** Explicit BCP 47 locale for separators; omitted keeps the deterministic default. */
  numberLocale?: string;
  /** Overrides theme styling for the painted column header. */
  headerStyle?: CellStyle;
  /** Base style merged beneath each cell's own style. */
  cellStyle?: CellStyle;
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
