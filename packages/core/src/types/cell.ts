// Cell value, style, format, and column contracts for @sheetwrite/core.
// No runtime values live here.

import type { Range } from "./coordinates.js";
import type { Style } from "./style.js";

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
   * What changes in the look of a matching cell. Colour scales, data bars
   * and icon sets draw themselves and take `{}`.
   */
  style: Style;
  /** Stop evaluating lower-precedence rules for a cell when this rule matches. */
  stopIfTrue?: boolean;
}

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

/** What a column's cells look like that have no format of their own. */
export interface ColumnCellStyle extends Omit<Style, "numberFormat"> {
  /** Not here: a column's number format is `Column.numberFormat`. */
  numberFormat?: never;
}

/** Schema and default presentation for one workbook column. */
export interface Column {
  /** Non-empty key, unique within the sheet, used to map input and datasource values. */
  key: string;
  /** Schema label used by table exports and data-grid presentation headers. */
  header: string;
  /** Unzoomed column width in CSS pixels. */
  width: number;
  /**
   * Excel number-format code, e.g. "#,##0.00", of the cells without one of their
   * own. As in Excel, `@` keeps what is typed as text, and numbers in a date
   * format are dates.
   */
  numberFormat?: string;
  /** Explicit BCP 47 locale for separators; omitted keeps the deterministic default. */
  numberLocale?: string;
  /** Overrides theme styling for the painted column header. */
  headerStyle?: Style;
  /** How cells look that have no format of their own. */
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
