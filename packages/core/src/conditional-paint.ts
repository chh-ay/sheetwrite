// Colour scales, data bars and icon sets: the colour, bar or icon a number
// takes, and the thresholds the engine resolves for them. How a cell draws
// a bar or an icon is in conditional-draw.ts. Loaded on demand through
// `conditionalPaint` in conditional-paint-loader.ts.

import { CONDITIONAL_THRESHOLD_KINDS } from "./store/wire-tags.js";
import type {
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIcon,
  ConditionalThreshold,
} from "./types/cell.js";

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

type VisualPredicate = Extract<
  ConditionalFormatPredicate,
  { kind: "colorScale" | "dataBar" | "iconSet" }
>;

/** The thresholds of a colour scale, data bar or icon set, lowest first; none for other rules. */
function predicate_thresholds(when: ConditionalFormatPredicate): readonly ConditionalThreshold[] {
  if (when.kind === "colorScale") return when.points;
  if (when.kind === "dataBar") return [when.min, when.max];
  if (when.kind === "iconSet") return when.thresholds;
  return [];
}

/**
 * Appends the thresholds of `when` to the `setConditionalRules` inputs: its
 * count, then a kind and a number per threshold to `nums`, and its formula,
 * or "" for a number, to `formulas`.
 */
export function encodeThresholds(when: VisualPredicate, nums: number[], formulas: string[]): void {
  const points = predicate_thresholds(when);
  nums.push(points.length);
  for (const point of points) {
    nums.push(
      CONDITIONAL_THRESHOLD_KINDS[point.type],
      typeof point.value === "number" ? point.value : 0,
    );
    formulas.push(typeof point.value === "string" ? point.value : "");
  }
}

/**
 * The resolved thresholds of each rule that reached a window, by its place
 * among `active`, cut from the window's `values` in that order; undefined
 * for rules without thresholds.
 */
export function activeThresholds(
  rules: readonly ConditionalFormatRule[],
  active: Uint32Array,
  values: Float64Array,
): (Float64Array | undefined)[] {
  const thresholds: (Float64Array | undefined)[] = [];
  let offset = 0;
  for (const index of active) {
    const rule = rules[index];
    const count = rule ? predicate_thresholds(rule.when).length : 0;
    thresholds.push(count > 0 ? values.subarray(offset, offset + count) : undefined);
    offset += count;
  }
  return thresholds;
}

/**
 * What a colour scale, data bar or icon set adds to the style of a cell
 * showing `value`, given the rule's resolved `thresholds`: nothing when its
 * range has no numbers.
 */
export function visualPaint(
  when: VisualPredicate,
  thresholds: Float64Array,
  value: number,
): ConditionalPaint & { backgroundColor?: string } {
  if (when.kind === "colorScale") {
    const color = scale_color(when.points, thresholds, value);
    return color === undefined ? {} : { backgroundColor: color };
  }
  const hide = when.showValue === false ? { hideValue: true } : {};
  if (when.kind === "dataBar") {
    const bar = data_bar_paint(
      when,
      [thresholds[0] ?? Number.NaN, thresholds[1] ?? Number.NaN],
      value,
    );
    return bar === undefined ? {} : { conditionalBar: bar, ...hide };
  }
  const icon = icon_for(when, thresholds, value);
  return icon === undefined ? {} : { conditionalIcon: icon, ...hide };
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
function scale_color(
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
function data_bar_paint(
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
function icon_for(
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
