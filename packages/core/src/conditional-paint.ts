// Colour scales, data bars and icon sets: the colour, bar or icon a number
// takes, and how a cell draws it, after the shapes and colours of Excel's
// own (the bar inset from the gridlines and fading to the cell's background,
// the icon at the cell's left edge), and the thresholds the engine resolves
// for them. Loaded on demand through `conditionalPaint` in
// conditional-paint-loader.ts.

import { CONDITIONAL_THRESHOLD_KINDS } from "./store/wire-tags.js";
import type {
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIcon,
  ConditionalIconSetName,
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

type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/** Space between a data bar and the cell's gridlines, in CSS pixels at zoom 1. */
const BAR_INSET = 2;
/** Dash and gap of a data bar's axis, in CSS pixels at zoom 1. */
const AXIS_DASH = [2, 1];

/** Icons are drawn on a grid this many units wide, scaled to the icon's size. */
const ICON_GRID = 16;
/** Largest icon, in CSS pixels at zoom 1, as Excel draws them at 100 %. */
const ICON_SIZE = 16;
/** Space between an icon and the cell's left gridline, in CSS pixels at zoom 1. */
const ICON_INSET = 2;

const RED = "#D9372B";
const YELLOW = "#F2B705";
const GREEN = "#2F9E44";
const GRAY = "#808080";
const BLACK = "#262626";
const PINK = "#F19C9C";
const BLUE = "#3E7CC0";
const EMPTY = "#D9D9D9";
const WHITE = "#FFFFFF";

/** Arrow directions, as turns clockwise from up. */
const UP = 0;
const UP_RIGHT = Math.PI / 4;
const RIGHT = Math.PI / 2;
const DOWN_RIGHT = (3 * Math.PI) / 4;
const DOWN = Math.PI;

/**
 * Paints `bar` in the cell at `x`, `y` of `w` by `h`: a bar between its
 * start and end, solid or fading to `fade`, with its border and axis.
 * Excel fades to white, its cells' colour; the grid passes its own
 * background, so the cell's text stays readable in a dark theme.
 */
export function paintDataBar(
  ctx: Ctx,
  bar: ConditionalBarPaint,
  [x, y, w, h]: readonly [number, number, number, number],
  { zoom, fade }: { readonly zoom: number; readonly fade: string },
): void {
  const inset = Math.max(1, Math.round(BAR_INSET * zoom));
  const inner_x = x + inset;
  const inner_w = w - inset * 2;
  const top = y + inset;
  const height = h - inset * 2;
  if (inner_w <= 0 || height <= 0) return;

  const left = inner_x + bar.start * inner_w;
  const right = inner_x + bar.end * inner_w;
  ctx.save();
  if (right > left) {
    if (bar.gradient) {
      const gradient = ctx.createLinearGradient(left, 0, right, 0);
      gradient.addColorStop(0, bar.solidAt === "start" ? bar.color : fade);
      gradient.addColorStop(1, bar.solidAt === "start" ? fade : bar.color);
      ctx.fillStyle = gradient;
    } else {
      ctx.fillStyle = bar.color;
    }
    ctx.fillRect(left, top, right - left, height);
    if (bar.border) {
      ctx.strokeStyle = bar.border;
      ctx.lineWidth = 1;
      ctx.strokeRect(left + 0.5, top + 0.5, Math.max(0, right - left - 1), height - 1);
    }
  }
  if (bar.axis) {
    const axis_x = Math.round(inner_x + bar.axis.at * inner_w) + 0.5;
    ctx.strokeStyle = bar.axis.color;
    ctx.lineWidth = 1;
    ctx.setLineDash(AXIS_DASH.map((length) => length * zoom));
    ctx.beginPath();
    ctx.moveTo(axis_x, top);
    ctx.lineTo(axis_x, top + height);
    ctx.stroke();
  }
  ctx.restore();
}

/** The width an icon takes at the cell's left, its inset included, for a cell `h` high. */
export function iconWidth(h: number, zoom: number): number {
  return Math.min(ICON_SIZE * zoom, h - 2) + ICON_INSET * zoom * 2;
}

/** Paints `icon` at the left of the cell at `x`, `y` that is `h` high, centred on its middle. */
export function paintConditionalIcon(
  ctx: Ctx,
  icon: ConditionalIcon,
  [x, y, h]: readonly [number, number, number],
  zoom: number,
): void {
  const size = Math.min(ICON_SIZE * zoom, h - 2);
  if (size <= 0) return;
  const draw = ICON_DRAWINGS[icon.set]?.[icon.index];
  if (!draw) return;

  ctx.save();
  ctx.translate(x + ICON_INSET * zoom, y + (h - size) / 2);
  ctx.scale(size / ICON_GRID, size / ICON_GRID);
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  draw(ctx);
  ctx.restore();
}

type IconDrawing = (ctx: Ctx) => void;

/** Starts a closed path through `points`. */
function trace(ctx: Ctx, points: readonly (readonly [number, number])[]): void {
  ctx.beginPath();
  for (const [index, [px, py]] of points.entries()) {
    if (index === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.closePath();
}

function fill_path(ctx: Ctx, color: string, points: readonly (readonly [number, number])[]): void {
  ctx.fillStyle = color;
  trace(ctx, points);
  ctx.fill();
}

function disc(ctx: Ctx, color: string, radius = 6.5): void {
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.arc(8, 8, radius, 0, Math.PI * 2);
  ctx.fill();
}

function arrow(color: string, turn: number): IconDrawing {
  return (ctx) => {
    ctx.translate(8, 8);
    ctx.rotate(turn);
    ctx.translate(-8, -8);
    fill_path(ctx, color, [
      [8, 1.5],
      [14, 7.5],
      [10.25, 7.5],
      [10.25, 14.5],
      [5.75, 14.5],
      [5.75, 7.5],
      [2, 7.5],
    ]);
  };
}

function flag(color: string): IconDrawing {
  return (ctx) => {
    ctx.fillStyle = GRAY;
    ctx.fillRect(3, 1.5, 1.5, 13);
    fill_path(ctx, color, [
      [4.5, 1.5],
      [14, 5],
      [4.5, 8.5],
    ]);
  };
}

function light(color: string): IconDrawing {
  return (ctx) => disc(ctx, color);
}

function rimmed_light(color: string): IconDrawing {
  return (ctx) => {
    ctx.fillStyle = BLACK;
    ctx.beginPath();
    ctx.roundRect(1, 1, 14, 14, 3);
    ctx.fill();
    disc(ctx, color, 5);
  };
}

/** A white or coloured mark: a cross, an exclamation mark or a tick. */
function mark(ctx: Ctx, kind: "cross" | "alert" | "tick", color: string, weight: number): void {
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = weight;
  ctx.beginPath();
  if (kind === "cross") {
    ctx.moveTo(5, 5);
    ctx.lineTo(11, 11);
    ctx.moveTo(11, 5);
    ctx.lineTo(5, 11);
    ctx.stroke();
  } else if (kind === "tick") {
    ctx.moveTo(4.5, 8.5);
    ctx.lineTo(7, 11);
    ctx.lineTo(11.5, 5);
    ctx.stroke();
  } else {
    ctx.moveTo(8, 4);
    ctx.lineTo(8, 9);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(8, 11.75, weight * 0.6, 0, Math.PI * 2);
    ctx.fill();
  }
}

function symbol(kind: "cross" | "alert" | "tick", color: string, circled: boolean): IconDrawing {
  return (ctx) => {
    if (circled) {
      disc(ctx, color);
      mark(ctx, kind, WHITE, 2);
    } else {
      mark(ctx, kind, color, 3);
    }
  };
}

/** A five-point star filled to `share` from the left: 0, a half or whole. */
function star(share: number): IconDrawing {
  return (ctx) => {
    const points: [number, number][] = [];
    for (let point = 0; point < 10; point++) {
      const radius = point % 2 === 0 ? 7 : 3;
      const angle = (point * Math.PI) / 5 - Math.PI / 2;
      points.push([8 + radius * Math.cos(angle), 8.5 + radius * Math.sin(angle)]);
    }
    trace(ctx, points);
    if (share > 0) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, 0, ICON_GRID * share, ICON_GRID);
      ctx.clip();
      fill_path(ctx, YELLOW, points);
      ctx.restore();
    }
    ctx.strokeStyle = YELLOW;
    ctx.lineWidth = 1;
    ctx.stroke();
  };
}

/** Signal bars, `filled` of four coloured. */
function rating(filled: number): IconDrawing {
  return (ctx) => {
    for (let bar = 0; bar < 4; bar++) {
      const height = 4 + bar * 3;
      ctx.fillStyle = bar < filled ? BLUE : EMPTY;
      ctx.fillRect(1.5 + bar * 3.5, 14.5 - height, 2.5, height);
    }
  };
}

/** A circle filled clockwise from the top by `quarters` quarters. */
function quarters(count: number): IconDrawing {
  return (ctx) => {
    disc(ctx, WHITE, 6.5);
    if (count > 0) {
      ctx.fillStyle = BLACK;
      ctx.beginPath();
      ctx.moveTo(8, 8);
      ctx.arc(8, 8, 6.5, -Math.PI / 2, -Math.PI / 2 + (count * Math.PI) / 2);
      ctx.closePath();
      ctx.fill();
    }
    ctx.strokeStyle = BLACK;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.arc(8, 8, 6.5, 0, Math.PI * 2);
    ctx.stroke();
  };
}

/** Four squares in a grid, `filled` of them coloured. */
function boxes(filled: number): IconDrawing {
  return (ctx) => {
    const corners: [number, number][] = [
      [2, 9],
      [9, 9],
      [2, 2],
      [9, 2],
    ];
    for (const [index, [bx, by]] of corners.entries()) {
      ctx.fillStyle = index < filled ? BLUE : EMPTY;
      ctx.fillRect(bx, by, 5, 5);
    }
  };
}

const DIAMOND: IconDrawing = (ctx) =>
  fill_path(ctx, RED, [
    [8, 1.5],
    [14.5, 8],
    [8, 14.5],
    [1.5, 8],
  ]);
const WARNING_TRIANGLE: IconDrawing = (ctx) =>
  fill_path(ctx, YELLOW, [
    [8, 1.5],
    [15, 14],
    [1, 14],
  ]);
const TRIANGLE_UP: IconDrawing = (ctx) =>
  fill_path(ctx, GREEN, [
    [8, 3],
    [14, 12.5],
    [2, 12.5],
  ]);
const TRIANGLE_DOWN: IconDrawing = (ctx) =>
  fill_path(ctx, RED, [
    [2, 3.5],
    [14, 3.5],
    [8, 13],
  ]);
const DASH: IconDrawing = (ctx) => {
  ctx.fillStyle = YELLOW;
  ctx.fillRect(3, 6.5, 10, 3);
};

const ARROW_SETS = (colors: readonly [string, string, string]) => ({
  three: [arrow(colors[0], DOWN), arrow(colors[1], RIGHT), arrow(colors[2], UP)],
  four: [
    arrow(colors[0], DOWN),
    arrow(colors[1], DOWN_RIGHT),
    arrow(colors[1], UP_RIGHT),
    arrow(colors[2], UP),
  ],
  five: [
    arrow(colors[0], DOWN),
    arrow(colors[1], DOWN_RIGHT),
    arrow(colors[1], RIGHT),
    arrow(colors[1], UP_RIGHT),
    arrow(colors[2], UP),
  ],
});
const COLOR_ARROWS = ARROW_SETS([RED, YELLOW, GREEN]);
const GRAY_ARROWS = ARROW_SETS([GRAY, GRAY, GRAY]);

/** Each set's icons, lowest band first, as Excel orders them. */
const ICON_DRAWINGS: Readonly<Record<ConditionalIconSetName, readonly IconDrawing[]>> = {
  "3Arrows": COLOR_ARROWS.three,
  "3ArrowsGray": GRAY_ARROWS.three,
  "3Flags": [flag(RED), flag(YELLOW), flag(GREEN)],
  "3TrafficLights1": [light(RED), light(YELLOW), light(GREEN)],
  "3TrafficLights2": [rimmed_light(RED), rimmed_light(YELLOW), rimmed_light(GREEN)],
  "3Signs": [DIAMOND, WARNING_TRIANGLE, light(GREEN)],
  "3Symbols": [
    symbol("cross", RED, true),
    symbol("alert", YELLOW, true),
    symbol("tick", GREEN, true),
  ],
  "3Symbols2": [
    symbol("cross", RED, false),
    symbol("alert", YELLOW, false),
    symbol("tick", GREEN, false),
  ],
  "3Stars": [star(0), star(0.5), star(1)],
  "3Triangles": [TRIANGLE_DOWN, DASH, TRIANGLE_UP],
  "4Arrows": COLOR_ARROWS.four,
  "4ArrowsGray": GRAY_ARROWS.four,
  "4RedToBlack": [light(BLACK), light(GRAY), light(PINK), light(RED)],
  "4Rating": [rating(1), rating(2), rating(3), rating(4)],
  "4TrafficLights": [light(BLACK), light(RED), light(YELLOW), light(GREEN)],
  "5Arrows": COLOR_ARROWS.five,
  "5ArrowsGray": GRAY_ARROWS.five,
  "5Rating": [rating(0), rating(1), rating(2), rating(3), rating(4)],
  "5Quarters": [quarters(0), quarters(1), quarters(2), quarters(3), quarters(4)],
  "5Boxes": [boxes(0), boxes(1), boxes(2), boxes(3), boxes(4)],
};
