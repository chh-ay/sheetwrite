// Conditional formatting rules as data: their limits, the areas a rule covers,
// how a rule follows an edit or a move, and whether it is valid. Painting and
// formula evaluation load on demand (conditional-paint-loader.ts). No state.
// Callers: the store, codec, rebase, sheet copy, paste and the rules dialog.

import { shiftA1Refs } from "./a1.js";
import { conditionalFormulas, conditionalPaint } from "./conditional-paint-loader.js";
import type {
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalOperand,
  ConditionalThreshold,
} from "./types/cell.js";
import type { Range } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";

/**
 * Maximum ordered conditional-format rules admitted per worksheet. Excel sets
 * no number; this bound keeps snapshots and the per-window rule scan bounded.
 */
export const MAX_CONDITIONAL_FORMAT_RULES = 65_536;

/** Maximum serialized formula predicate source; parsing/evaluation stays bounded per visible cell. */
export const MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH = 8_192;

/**
 * Most areas one rule covers. Excel sets no number; this bound keeps a
 * window's area tests and a range rule's walk bounded.
 */
export const MAX_CONDITIONAL_FORMAT_AREAS = 1_024;

/** The areas a rule covers: its `range`, then its further `ranges`. */
export function ruleAreas(rule: ConditionalFormatRule): Range[] {
  return rule.ranges ? [rule.range, ...rule.ranges] : [rule.range];
}

function top_left(range: Range): { row: number; col: number } {
  return {
    row: Math.min(range.start.row, range.end.row),
    col: Math.min(range.start.col, range.end.col),
  };
}

/** `rule` over `areas`, its formulas as they are; undefined when none is left. */
export function ruleWithAreas(
  rule: ConditionalFormatRule,
  areas: readonly Range[],
): ConditionalFormatRule | undefined {
  const [first, ...rest] = areas;
  if (!first) return undefined;
  const { ranges: _, ...single } = rule;
  return { ...single, range: first, ...(rest.length > 0 ? { ranges: rest } : {}) };
}

/**
 * `rule` over `areas` instead of its own, or undefined when none is left.
 * Its formulas are written for its first area's top-left cell, so when
 * that cell changes they move with it, as Excel rewrites them.
 */
export function ruleOverAreas(
  rule: ConditionalFormatRule,
  areas: readonly Range[],
): ConditionalFormatRule | undefined {
  const moved = ruleWithAreas(rule, areas);
  if (!moved) return undefined;
  const from = top_left(rule.range);
  const to = top_left(moved.range);
  if (from.row === to.row && from.col === to.col) return moved;
  return {
    ...moved,
    when: mapPredicateFormulas(rule.when, (source) =>
      shiftA1Refs(source, to.row - from.row, to.col - from.col),
    ),
  };
}

/**
 * `rule` after a row or column edit that `move_area` carries each area
 * through (null for an area the edit removes) and `move_formula` carries
 * each formula through. When the first area goes, the formulas are first
 * written for the first area that stays. Undefined when no area stays.
 */
export function ruleThroughEdit(
  rule: ConditionalFormatRule,
  move_area: (area: Range) => Range | null,
  move_formula: (source: string) => string,
): ConditionalFormatRule | undefined {
  const areas = ruleAreas(rule);
  const moved = areas.map(move_area);
  const first = moved.findIndex((area) => area !== null);
  if (first < 0) return undefined;
  const anchored = first === 0 ? rule : ruleOverAreas(rule, areas.slice(first))!;
  return ruleWithAreas(
    { ...anchored, when: mapPredicateFormulas(anchored.when, move_formula) },
    moved.filter((area): area is Range => area !== null),
  );
}

/** Excel's limits on a Top/Bottom rule's rank, as items and as a percent. */
const MAX_TOP_ITEMS = 1_000;
const MAX_TOP_PERCENT = 100;
/** Standard deviations an Above/Below Average rule may move its bound, as Excel offers them. */
const MAX_STD_DEVS = 3;

const HEX_COLOR = /^#[\dA-Fa-f]{6}$/u;

/** Excel's icon sets; the digit each name starts with is its number of icons. */
const ICON_SET =
  /^(?:3(?:Arrows(?:Gray)?|Flags|TrafficLights[12]|Signs|Symbols2?|Stars|Triangles)|4(?:Arrows(?:Gray)?|RedToBlack|Rating|TrafficLights)|5(?:Arrows(?:Gray)?|Rating|Quarters|Boxes))$/u;

/** How many icons the icon set `name` has; undefined for a name that is not one. */
export function iconSetSize(name: unknown): number | undefined {
  return typeof name === "string" && ICON_SET.test(name) ? Number(name[0]) : undefined;
}

const SINGLE_COMPARISON =
  /^(?:equal|notEqual|greaterThan|lessThan|greaterThanOrEqual|lessThanOrEqual)$/u;

const DATE_PERIOD = /^(?:yesterday|today|tomorrow|last7Days|(?:last|this|next)(?:Week|Month))$/u;

/** Threshold types that take a `value`, and those that take none. */
const THRESHOLD_WITH_VALUE = /^(?:number|percent|percentile|formula)$/u;
const THRESHOLD_WITHOUT_VALUE = /^(?:min|max|autoMin|autoMax)$/u;

/** Whether `kind` names a colour scale, data bar or icon set, which draw themselves. */
export function isVisualPredicate(
  when: ConditionalFormatPredicate,
): when is Extract<ConditionalFormatPredicate, { kind: "colorScale" | "dataBar" | "iconSet" }> {
  return when.kind === "colorScale" || when.kind === "dataBar" || when.kind === "iconSet";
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

/**
 * Whether the engine evaluates `when` as the formula Excel defines it by,
 * which `conditionalFormulas` writes.
 */
export function isFormulaPredicate(
  when: ConditionalFormatPredicate,
): when is Extract<
  ConditionalFormatPredicate,
  { kind: "compare" | "text" | "noBlanks" | "errors" | "noErrors" | "date" }
> {
  return (
    when.kind === "compare" ||
    when.kind === "text" ||
    when.kind === "noBlanks" ||
    when.kind === "errors" ||
    when.kind === "noErrors" ||
    when.kind === "date"
  );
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

type Fields = Record<string, unknown>;

/** Whether each of `keys` of `value` is absent or a boolean. */
function flags(value: Fields, keys: readonly string[]): boolean {
  return keys.every((key) => value[key] === undefined || typeof value[key] === "boolean");
}

/** Whether `value` is absent or, as text, matches `pattern`. */
function optional_match(value: unknown, pattern: RegExp): boolean {
  return value === undefined || pattern.test(String(value));
}

function integer_in(value: unknown, low: number, high: number): boolean {
  return Number.isInteger(value) && Number(value) >= low && Number(value) <= high;
}

function valid_threshold(value: unknown): boolean {
  if (typeof value !== "object" || value === null) return false;
  const { type, value: operand } = value as Fields;
  if (THRESHOLD_WITHOUT_VALUE.test(String(type))) return operand === undefined;
  return THRESHOLD_WITH_VALUE.test(String(type)) && valid_operand(operand);
}

function valid_color(value: unknown): boolean {
  return typeof value === "string" && HEX_COLOR.test(value);
}

function valid_percent(value: unknown): boolean {
  return typeof value === "number" && value >= 0 && value <= 100;
}

function valid_icon(value: unknown): boolean {
  if (value === null) return true;
  if (typeof value !== "object") return false;
  const { set, index } = value as Fields;
  return integer_in(index, 0, (iconSetSize(set) ?? 0) - 1);
}

function valid_data_bar(when: Fields): boolean {
  const lengths = [when["minLength"] ?? 0, when["maxLength"] ?? 100];
  return (
    valid_threshold(when["min"]) &&
    valid_threshold(when["max"]) &&
    valid_color(when["color"]) &&
    ["borderColor", "negativeColor", "negativeBorderColor", "axisColor"].every(
      (key) => when[key] === undefined || valid_color(when[key]),
    ) &&
    flags(when, ["gradient", "showValue"]) &&
    optional_match(when["axisPosition"], /^(?:automatic|middle|none)$/u) &&
    optional_match(when["direction"], /^(?:leftToRight|rightToLeft)$/u) &&
    lengths.every(valid_percent) &&
    Number(lengths[0]) <= Number(lengths[1])
  );
}

function valid_icon_set(when: Fields): boolean {
  const { thresholds, customIcons: custom_icons } = when;
  const size = iconSetSize(when["icons"]);
  const sized = (list: unknown): list is unknown[] => Array.isArray(list) && list.length === size;
  return (
    sized(thresholds) &&
    thresholds.every(
      (point) => valid_threshold(point) && optional_match((point as Fields)["operator"], /^>=?$/u),
    ) &&
    flags(when, ["reverse", "showValue"]) &&
    (custom_icons === undefined || (sized(custom_icons) && custom_icons.every(valid_icon)))
  );
}

/** Whether a predicate of one of the kinds Sheetwrite added for Excel's rules has valid fields. */
function valid_excel_predicate(value: Fields): boolean {
  switch (value["kind"]) {
    case "compare":
      return /^(?:between|notBetween)$/u.test(String(value["operator"]))
        ? valid_operand(value["min"]) && valid_operand(value["max"])
        : SINGLE_COMPARISON.test(String(value["operator"])) && valid_operand(value["value"]);
    case "text":
      return (
        /^(?:notContains|beginsWith|endsWith)$/u.test(String(value["operator"])) &&
        typeof value["text"] === "string"
      );
    case "date":
      return DATE_PERIOD.test(String(value["period"]));
    case "top":
      return (
        integer_in(value["rank"], 1, value["percent"] === true ? MAX_TOP_PERCENT : MAX_TOP_ITEMS) &&
        flags(value, ["percent", "bottom"])
      );
    case "average":
      return (
        flags(value, ["below", "orEqual"]) &&
        (value["stdDev"] === undefined || integer_in(value["stdDev"], 1, MAX_STD_DEVS))
      );
    case "colorScale": {
      const points = value["points"];
      return (
        Array.isArray(points) &&
        (points.length === 2 || points.length === 3) &&
        points.every((point) => valid_threshold(point) && valid_color((point as Fields)["color"]))
      );
    }
    case "dataBar":
      return valid_data_bar(value);
    case "iconSet":
      return valid_icon_set(value);
    default:
      return /^(?:greaterThan|lessThan|equal|contains|formula|noBlanks|errors|noErrors|duplicates|unique)$/u.test(
        String(value["kind"]),
      );
  }
}

/**
 * Why `value` is not a valid predicate; undefined when it is valid. The
 * fields of the first five kinds (`greaterThan` to `formula`) are left to
 * the snapshot validator, which reports each one at its own path.
 */
export function conditionalPredicateProblem(value: Fields): string | undefined {
  return valid_excel_predicate(value)
    ? undefined
    : `Conditional format predicate ${String(value["kind"])} is invalid`;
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
    const areas = ruleAreas(rule);
    return (
      areas.length <= MAX_CONDITIONAL_FORMAT_AREAS &&
      areas.every((area) => {
        const start_row = Math.min(area.start.row, area.end.row);
        const start_col = Math.min(area.start.col, area.end.col);
        const end_row = Math.max(area.start.row, area.end.row);
        const end_col = Math.max(area.start.col, area.end.col);
        return (
          area.sheet === sheet.id &&
          Number.isInteger(start_row) &&
          start_row >= 0 &&
          Number.isInteger(start_col) &&
          start_col >= 0 &&
          Number.isInteger(end_row) &&
          end_row < sheet.rowCount &&
          Number.isInteger(end_col) &&
          end_col < sheet.columns.length
        );
      })
    );
  });
}

/**
 * Starts loading what `rules` need beyond the rule model: the painter of
 * colour scales, data bars and icon sets, and the formulas of cell-value,
 * text, blank, error and date rules.
 */
export function preloadConditionalModules(
  rules: readonly ConditionalFormatRule[] | undefined,
): void {
  if (!rules) return;
  if (conditionalPaint.loaded === null && rules.some((rule) => isVisualPredicate(rule.when))) {
    void conditionalPaint.load();
  }
  if (conditionalFormulas.loaded === null && rules.some((rule) => isFormulaPredicate(rule.when))) {
    void conditionalFormulas.load();
  }
}
