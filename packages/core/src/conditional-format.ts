import { cellA1 } from "./a1.js";
import type {
  ConditionalDatePeriod,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIcon,
  ConditionalIconSetName,
  ConditionalOperand,
  ConditionalThreshold,
} from "./types/cell.js";
import type { Sheet } from "./types/document.js";

/**
 * Maximum ordered conditional-format rules admitted per worksheet. Excel sets
 * no number; this bound keeps snapshots and the per-window rule scan bounded.
 */
export const MAX_CONDITIONAL_FORMAT_RULES = 65_536;

/** Maximum serialized formula predicate source; parsing/evaluation stays bounded per visible cell. */
export const MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH = 8_192;

/** Excel's limits on a Top/Bottom rule's rank, as items and as a percent. */
const MAX_TOP_ITEMS = 1_000;
const MAX_TOP_PERCENT = 100;
/** Standard deviations an Above/Below Average rule may move its bound, as Excel offers them. */
const MAX_STD_DEVS = 3;

const HEX_COLOR = /^#[\dA-Fa-f]{6}$/u;

/** Icons in each set, by the digit its name starts with. */
export const ICON_SET_SIZES: Readonly<Record<ConditionalIconSetName, number>> = {
  "3Arrows": 3,
  "3ArrowsGray": 3,
  "3Flags": 3,
  "3TrafficLights1": 3,
  "3TrafficLights2": 3,
  "3Signs": 3,
  "3Symbols": 3,
  "3Symbols2": 3,
  "3Stars": 3,
  "3Triangles": 3,
  "4Arrows": 4,
  "4ArrowsGray": 4,
  "4RedToBlack": 4,
  "4Rating": 4,
  "4TrafficLights": 4,
  "5Arrows": 5,
  "5ArrowsGray": 5,
  "5Rating": 5,
  "5Quarters": 5,
  "5Boxes": 5,
};

/** Each threshold type, and whether it takes a `value`. */
const THRESHOLD_TAKES_VALUE: Readonly<Record<ConditionalThreshold["type"], boolean>> = {
  min: false,
  max: false,
  autoMin: false,
  autoMax: false,
  number: true,
  percent: true,
  percentile: true,
  formula: true,
};

/** Whether `kind` names a colour scale, data bar or icon set, which draw themselves. */
export function isVisualPredicate(
  when: ConditionalFormatPredicate,
): when is Extract<ConditionalFormatPredicate, { kind: "colorScale" | "dataBar" | "iconSet" }> {
  return when.kind === "colorScale" || when.kind === "dataBar" || when.kind === "iconSet";
}

/** The thresholds of a colour scale, data bar or icon set, lowest first; none for other rules. */
export function predicateThresholds(
  when: ConditionalFormatPredicate,
): readonly ConditionalThreshold[] {
  if (when.kind === "colorScale") return when.points;
  if (when.kind === "dataBar") return [when.min, when.max];
  if (when.kind === "iconSet") return when.thresholds;
  return [];
}

/**
 * `when` with each of its formulas passed through `map`: a formula rule's
 * source, formula operands and formula thresholds. Text and numbers stay.
 */
export function mapPredicateFormulas(
  when: ConditionalFormatPredicate,
  map: (source: string) => string,
): ConditionalFormatPredicate {
  const operand = (value: ConditionalOperand): ConditionalOperand =>
    typeof value === "string" ? map(value) : value;
  const threshold = <T extends ConditionalThreshold>(point: T): T =>
    point.value === undefined ? point : { ...point, value: operand(point.value) };
  switch (when.kind) {
    case "formula":
      return { kind: "formula", source: map(when.source) };
    case "compare":
      return "value" in when
        ? { ...when, value: operand(when.value) }
        : { ...when, min: operand(when.min), max: operand(when.max) };
    case "colorScale":
      return { ...when, points: when.points.map(threshold) };
    case "dataBar":
      return { ...when, min: threshold(when.min), max: threshold(when.max) };
    case "iconSet":
      return { ...when, thresholds: when.thresholds.map(threshold) };
    default:
      return when;
  }
}

/** A formula operand without its `=`, in brackets so it binds as one value; a number as written. */
function operand_text(value: ConditionalOperand): string {
  return typeof value === "number" ? String(value) : `(${value.slice(1)})`;
}

const COMPARISONS = {
  equal: "=",
  notEqual: "<>",
  greaterThan: ">",
  lessThan: "<",
  greaterThanOrEqual: ">=",
  lessThanOrEqual: "<=",
} as const;

/**
 * Excel's formula for each "A Date Occurring" period, with `{0}` for the
 * cell: the formula Excel writes beside a `timePeriod` rule.
 */
const DATE_PERIOD_FORMULAS: Readonly<Record<ConditionalDatePeriod, string>> = {
  today: "FLOOR({0},1)=TODAY()",
  yesterday: "FLOOR({0},1)=TODAY()-1",
  tomorrow: "FLOOR({0},1)=TODAY()+1",
  last7Days: "AND(TODAY()-FLOOR({0},1)<=6,FLOOR({0},1)<=TODAY())",
  lastWeek:
    "AND(TODAY()-ROUNDDOWN({0},0)>=(WEEKDAY(TODAY())),TODAY()-ROUNDDOWN({0},0)<(WEEKDAY(TODAY())+7))",
  thisWeek:
    "AND(TODAY()-ROUNDDOWN({0},0)<=WEEKDAY(TODAY())-1,ROUNDDOWN({0},0)-TODAY()<=7-WEEKDAY(TODAY()))",
  nextWeek:
    "AND(ROUNDDOWN({0},0)-TODAY()>(7-WEEKDAY(TODAY())),ROUNDDOWN({0},0)-TODAY()<(15-WEEKDAY(TODAY())))",
  lastMonth: "AND(MONTH({0})=MONTH(EDATE(TODAY(),0-1)),YEAR({0})=YEAR(EDATE(TODAY(),0-1)))",
  thisMonth: "AND(MONTH({0})=MONTH(TODAY()),YEAR({0})=YEAR(TODAY()))",
  nextMonth: "AND(MONTH({0})=MONTH(EDATE(TODAY(),0+1)),YEAR({0})=YEAR(EDATE(TODAY(),0+1)))",
};

/**
 * The formula, with its `=`, that decides `when` for the rule's top-left cell
 * at `row` and `col`, as Excel defines the rule and writes it beside the
 * rule in a file. Undefined for rules that are not a formula of their cell:
 * the value predicates the engine tests directly, and the rules that read
 * their whole range.
 */
export function predicateFormula(
  when: ConditionalFormatPredicate,
  row: number,
  col: number,
): string | undefined {
  const cell = cellA1(row, col);
  switch (when.kind) {
    case "formula":
      return when.source;
    case "compare": {
      if ("value" in when)
        return `=${cell}${COMPARISONS[when.operator]}${operand_text(when.value)}`;
      const [low, high] = [operand_text(when.min), operand_text(when.max)];
      const inside = `OR(AND(${cell}>=${low},${cell}<=${high}),AND(${cell}>=${high},${cell}<=${low}))`;
      return when.operator === "between" ? `=${inside}` : `=NOT(${inside})`;
    }
    case "text": {
      const text = `"${when.text.replaceAll('"', '""')}"`;
      if (when.operator === "notContains") return `=ISERROR(SEARCH(${text},${cell}))`;
      if (when.operator === "beginsWith") return `=LEFT(${cell},LEN(${text}))=${text}`;
      return `=RIGHT(${cell},LEN(${text}))=${text}`;
    }
    case "noBlanks":
      return `=LEN(TRIM(${cell}))>0`;
    case "errors":
      return `=ISERROR(${cell})`;
    case "noErrors":
      return `=NOT(ISERROR(${cell}))`;
    case "date":
      return `=${DATE_PERIOD_FORMULAS[when.period].replaceAll("{0}", cell)}`;
    default:
      return undefined;
  }
}

function valid_formula(value: unknown): boolean {
  return (
    typeof value === "string" &&
    value.startsWith("=") &&
    value.length <= MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH
  );
}

function valid_operand(value: unknown): boolean {
  return (typeof value === "number" && Number.isFinite(value)) || valid_formula(value);
}

function valid_threshold(value: unknown): boolean {
  if (typeof value !== "object" || value === null) return false;
  const { type, value: operand } = value as Record<string, unknown>;
  if (typeof type !== "string" || !Object.hasOwn(THRESHOLD_TAKES_VALUE, type)) return false;
  return THRESHOLD_TAKES_VALUE[type as ConditionalThreshold["type"]]
    ? valid_operand(operand)
    : operand === undefined;
}

function valid_color(value: unknown): boolean {
  return typeof value === "string" && HEX_COLOR.test(value);
}

function optional<T>(value: unknown, check: (value: unknown) => T): boolean {
  return value === undefined || Boolean(check(value));
}

function is_boolean(value: unknown): boolean {
  return typeof value === "boolean";
}

function valid_percent(value: unknown): boolean {
  return typeof value === "number" && value >= 0 && value <= 100;
}

function valid_icon(value: unknown): boolean {
  if (value === null) return true;
  if (typeof value !== "object") return false;
  const { set, index } = value as Record<string, unknown>;
  const size = typeof set === "string" ? ICON_SET_SIZES[set as ConditionalIconSetName] : undefined;
  return (
    size !== undefined && Number.isInteger(index) && Number(index) >= 0 && Number(index) < size
  );
}

function valid_data_bar(when: Record<string, unknown>): boolean {
  const lengths = [when["minLength"] ?? 0, when["maxLength"] ?? 100];
  return (
    valid_threshold(when["min"]) &&
    valid_threshold(when["max"]) &&
    valid_color(when["color"]) &&
    ["borderColor", "negativeColor", "negativeBorderColor", "axisColor"].every((key) =>
      optional(when[key], valid_color),
    ) &&
    optional(when["gradient"], is_boolean) &&
    optional(when["showValue"], is_boolean) &&
    optional(when["axisPosition"], (value) =>
      ["automatic", "middle", "none"].includes(String(value)),
    ) &&
    optional(when["direction"], (value) =>
      ["leftToRight", "rightToLeft"].includes(String(value)),
    ) &&
    lengths.every(valid_percent) &&
    Number(lengths[0]) <= Number(lengths[1])
  );
}

function valid_icon_set(when: Record<string, unknown>): boolean {
  const { icons, thresholds, customIcons: custom_icons } = when;
  const size =
    typeof icons === "string" ? ICON_SET_SIZES[icons as ConditionalIconSetName] : undefined;
  return (
    size !== undefined &&
    Array.isArray(thresholds) &&
    thresholds.length === size &&
    thresholds.every(
      (point: unknown) =>
        valid_threshold(point) &&
        optional((point as Record<string, unknown>)["operator"], (value) =>
          [">=", ">"].includes(String(value)),
        ),
    ) &&
    optional(when["reverse"], is_boolean) &&
    optional(when["showValue"], is_boolean) &&
    optional(
      custom_icons,
      (value) => Array.isArray(value) && value.length === size && value.every(valid_icon),
    )
  );
}

/**
 * Why `value` is not a valid predicate; undefined when it is valid. The
 * fields of the first five kinds (`greaterThan` to `formula`) are left to
 * the snapshot validator, which reports each one at its own path.
 */
export function conditionalPredicateProblem(value: Record<string, unknown>): string | undefined {
  const kind = value["kind"];
  const valid = (() => {
    switch (kind) {
      case "greaterThan":
      case "lessThan":
      case "equal":
      case "contains":
      case "formula":
        return true;
      case "compare":
        return value["operator"] === "between" || value["operator"] === "notBetween"
          ? valid_operand(value["min"]) && valid_operand(value["max"])
          : typeof value["operator"] === "string" &&
              Object.hasOwn(COMPARISONS, value["operator"]) &&
              valid_operand(value["value"]);
      case "text":
        return (
          ["notContains", "beginsWith", "endsWith"].includes(String(value["operator"])) &&
          typeof value["text"] === "string"
        );
      case "noBlanks":
      case "errors":
      case "noErrors":
      case "duplicates":
      case "unique":
        return true;
      case "date":
        return Object.hasOwn(DATE_PERIOD_FORMULAS, String(value["period"]));
      case "top": {
        const limit = value["percent"] === true ? MAX_TOP_PERCENT : MAX_TOP_ITEMS;
        const rank = value["rank"];
        return (
          Number.isInteger(rank) &&
          Number(rank) >= 1 &&
          Number(rank) <= limit &&
          optional(value["percent"], is_boolean) &&
          optional(value["bottom"], is_boolean)
        );
      }
      case "average":
        return (
          optional(value["below"], is_boolean) &&
          optional(value["orEqual"], is_boolean) &&
          optional(
            value["stdDev"],
            (deviations) =>
              Number.isInteger(deviations) &&
              Number(deviations) >= 1 &&
              Number(deviations) <= MAX_STD_DEVS,
          )
        );
      case "colorScale": {
        const points = value["points"];
        return (
          Array.isArray(points) &&
          (points.length === 2 || points.length === 3) &&
          points.every(
            (point: unknown) =>
              valid_threshold(point) && valid_color((point as Record<string, unknown>)["color"]),
          )
        );
      }
      case "dataBar":
        return valid_data_bar(value);
      case "iconSet":
        return valid_icon_set(value);
      default:
        return false;
    }
  })();
  return valid ? undefined : `Conditional format predicate ${String(kind)} is invalid`;
}

/** Validate bounded, sheet-local renderer rules without allocating normalized range objects. */
export function validConditionalRules(
  sheet: Sheet,
  rules: readonly ConditionalFormatRule[],
): boolean {
  if (rules.length > MAX_CONDITIONAL_FORMAT_RULES) return false;
  return rules.every((rule) => {
    const formula_source = rule.when?.kind === "formula" ? rule.when.source : undefined;
    if (
      rule.range.sheet !== sheet.id ||
      (rule.stopIfTrue !== undefined && typeof rule.stopIfTrue !== "boolean") ||
      (rule.when?.kind === "formula" && !valid_formula(formula_source)) ||
      (typeof rule.when === "object" &&
        rule.when !== null &&
        conditionalPredicateProblem(rule.when as unknown as Record<string, unknown>) !== undefined)
    ) {
      return false;
    }
    const start_row = Math.min(rule.range.start.row, rule.range.end.row);
    const start_col = Math.min(rule.range.start.col, rule.range.end.col);
    const end_row = Math.max(rule.range.start.row, rule.range.end.row);
    const end_col = Math.max(rule.range.start.col, rule.range.end.col);
    return (
      Number.isInteger(start_row) &&
      start_row >= 0 &&
      Number.isInteger(start_col) &&
      start_col >= 0 &&
      Number.isInteger(end_row) &&
      end_row < sheet.rowCount &&
      Number.isInteger(end_col) &&
      end_col < sheet.columns.length
    );
  });
}

/** A data bar as one cell draws it, in fractions of the cell's width from its left edge. */
export interface ConditionalBarPaint {
  readonly start: number;
  readonly end: number;
  readonly color: string;
  readonly gradient: boolean;
  /** The colour end of a gradient: the axis side, or the left edge without an axis. */
  readonly solidAt: "start" | "end";
  readonly border?: string;
  readonly axis?: { readonly at: number; readonly color: string };
}

/**
 * Fields a window merges into a cell's style for the colour scales, data
 * bars and icon sets that hold there. They travel with the style to the
 * painter, including the worker's.
 */
export interface ConditionalPaint {
  conditionalBar?: ConditionalBarPaint;
  /** The icon to draw; `null` keeps the cell's band without an icon. */
  conditionalIcon?: ConditionalIcon | null;
  /** The rule shows its bar or icon without the cell's value. */
  hideValue?: boolean;
}

function channel(hex: string, offset: number): number {
  return Number.parseInt(hex.slice(offset, offset + 2), 16);
}

function mixed_color(low: string, high: string, share: number): string {
  let mixed = "#";
  for (const offset of [1, 3, 5]) {
    const value = Math.round(
      channel(low, offset) + (channel(high, offset) - channel(low, offset)) * share,
    );
    mixed += value.toString(16).padStart(2, "0");
  }
  return mixed.toUpperCase();
}

/**
 * The colour a number takes on a scale whose points resolved to
 * `thresholds`: the colour between the two points it falls between, in RGB,
 * as Excel blends them; the end colour past either end. Undefined when the
 * range has no numbers.
 */
export function scaleColor(
  points: readonly { readonly color: string }[],
  thresholds: ArrayLike<number>,
  value: number,
): string | undefined {
  const first = points[0];
  const last = points.at(-1);
  if (!first || !last || Number.isNaN(thresholds[0])) return undefined;

  if (value <= (thresholds[0] ?? value)) return first.color.toUpperCase();
  for (let index = 1; index < points.length; index++) {
    const low = thresholds[index - 1] ?? Number.NaN;
    const high = thresholds[index] ?? Number.NaN;
    const upper = points[index];
    const lower = points[index - 1];
    if (!upper || !lower || value > high) continue;
    return high > low
      ? mixed_color(lower.color, upper.color, (value - low) / (high - low))
      : upper.color.toUpperCase();
  }
  return last.color.toUpperCase();
}

const DEFAULT_NEGATIVE_BAR = "#FF0000";
const DEFAULT_AXIS = "#000000";
const PERCENT = 100;

function clamped(value: number): number {
  return Math.min(1, Math.max(0, value));
}

/**
 * Where a data bar's bar sits for `value`, given its resolved lowest and
 * highest threshold; undefined when the range has no numbers. Without an
 * axis, bars grow from the left edge between `minLength` and `maxLength`.
 * With one, the axis divides the cell in proportion to the negative and
 * positive spans (`automatic`) or at its middle, and each bar grows from it.
 */
export function dataBarPaint(
  bar: Extract<ConditionalFormatPredicate, { kind: "dataBar" }>,
  [low, high]: readonly [number, number],
  value: number,
): ConditionalBarPaint | undefined {
  if (Number.isNaN(low) || Number.isNaN(high)) return undefined;

  const shortest = (bar.minLength ?? 0) / PERCENT;
  const longest = (bar.maxLength ?? PERCENT) / PERCENT;
  const negative = value < 0;
  const color = negative ? (bar.negativeColor ?? DEFAULT_NEGATIVE_BAR) : bar.color;
  const border = negative ? bar.negativeBorderColor : bar.borderColor;
  const position = bar.axisPosition ?? "automatic";
  const has_axis = position === "middle" || (position === "automatic" && low < 0);
  let start: number;
  let end: number;
  let axis: number | undefined;
  if (has_axis) {
    const reach = Math.max(Math.abs(low), Math.abs(high));
    const left = position === "middle" ? -reach : Math.min(low, 0);
    const right = position === "middle" ? reach : Math.max(high, 0);
    axis = right > left ? -left / (right - left) : 0.5;
    const share = negative ? clamped(value / left) : clamped(value / right);
    const length = share * longest;
    [start, end] = negative ? [axis - length * axis, axis] : [axis, axis + length * (1 - axis)];
  } else {
    const share = high > low ? clamped((value - low) / (high - low)) : 1;
    [start, end] = [0, shortest + share * (longest - shortest)];
  }

  const solid_at = has_axis && negative ? "end" : "start";
  const paint = {
    start,
    end,
    color,
    gradient: bar.gradient ?? true,
    solidAt: solid_at,
    ...(border ? { border } : {}),
    ...(axis === undefined ? {} : { axis: { at: axis, color: bar.axisColor ?? DEFAULT_AXIS } }),
  } satisfies ConditionalBarPaint;
  if (bar.direction !== "rightToLeft") return paint;
  return {
    ...paint,
    start: 1 - end,
    end: 1 - start,
    solidAt: solid_at === "start" ? "end" : "start",
    ...(paint.axis ? { axis: { ...paint.axis, at: 1 - paint.axis.at } } : {}),
  };
}

/**
 * The icon a number takes in an icon set whose thresholds resolved to
 * `thresholds`: the band of the highest threshold it reaches. `null` for a
 * custom band without an icon; undefined when the range has no numbers.
 */
export function iconFor(
  set: Extract<ConditionalFormatPredicate, { kind: "iconSet" }>,
  thresholds: ArrayLike<number>,
  value: number,
): ConditionalIcon | null | undefined {
  if (Number.isNaN(thresholds[0])) return undefined;

  let band = 0;
  for (let index = 1; index < set.thresholds.length; index++) {
    const bound = thresholds[index] ?? Number.NaN;
    const reaches = set.thresholds[index]?.operator === ">" ? value > bound : value >= bound;
    if (reaches) band = index;
  }
  if (set.reverse) band = set.thresholds.length - 1 - band;
  if (set.customIcons) return set.customIcons[band] ?? null;
  return { set: set.icons, index: band };
}
