// How a cell draws a data bar or an icon, after the shapes and colours of
// Excel's own: the bar inset from the gridlines and fading to the cell's
// background, the icon at the cell's left edge. The render worker bundles it;
// the main thread loads it with `conditionalPaint` (conditional-paint-loader.ts).
// Both reach it through `conditionalDraw` (conditional-draw-slot.ts).

import type { ConditionalIcon, ConditionalIconSetName } from "./types/cell.js";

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

/** Width of a cached gradient strip: more steps than a bar has pixels. */
const GRADIENT_STRIP_WIDTH = 256;
/** Most strips kept: one per bar colour, fade colour and direction. */
const MAX_GRADIENT_STRIPS = 64;

/**
 * One pixel high gradients, by bar colour, fade colour and solid end. A
 * gradient bar is its strip stretched over the bar, so a frame builds no
 * gradient per cell; a strip is built once per colour, as Excel's bars of
 * one rule share theirs.
 */
const gradient_strips = new Map<string, OffscreenCanvas>();

function gradient_strip(
  color: string,
  fade: string,
  solid_at: ConditionalBarPaint["solidAt"],
): OffscreenCanvas | undefined {
  if (typeof OffscreenCanvas !== "function") return undefined;
  const key = `${color}|${fade}|${solid_at}`;
  let strip = gradient_strips.get(key);
  if (strip) return strip;
  strip = new OffscreenCanvas(GRADIENT_STRIP_WIDTH, 1);
  const strip_ctx = strip.getContext("2d");
  if (!strip_ctx) return undefined;
  const gradient = strip_ctx.createLinearGradient(0, 0, GRADIENT_STRIP_WIDTH, 0);
  gradient.addColorStop(0, solid_at === "start" ? color : fade);
  gradient.addColorStop(1, solid_at === "start" ? fade : color);
  strip_ctx.fillStyle = gradient;
  strip_ctx.fillRect(0, 0, GRADIENT_STRIP_WIDTH, 1);
  if (gradient_strips.size >= MAX_GRADIENT_STRIPS) gradient_strips.clear();
  gradient_strips.set(key, strip);
  return strip;
}

/**
 * Paints `bar` in the cell at `x`, `y` of `w` by `h`: a bar between its
 * start and end, solid or fading to `fade`, with its border and axis.
 * Excel fades to white, its cells' colour; the grid passes its own
 * background, so the cell's text stays readable in a dark theme. It runs
 * for every barred cell of every frame, so it saves and restores only the
 * context state it changes.
 */
function paint_data_bar(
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
  const { fillStyle: fill, strokeStyle: stroke, lineWidth: line_width } = ctx;
  if (right > left) {
    const strip = bar.gradient ? gradient_strip(bar.color, fade, bar.solidAt) : undefined;
    if (strip) {
      ctx.drawImage(strip, 0, 0, GRADIENT_STRIP_WIDTH, 1, left, top, right - left, height);
    } else if (bar.gradient) {
      const gradient = ctx.createLinearGradient(left, 0, right, 0);
      gradient.addColorStop(0, bar.solidAt === "start" ? bar.color : fade);
      gradient.addColorStop(1, bar.solidAt === "start" ? fade : bar.color);
      ctx.fillStyle = gradient;
      ctx.fillRect(left, top, right - left, height);
    } else {
      ctx.fillStyle = bar.color;
      ctx.fillRect(left, top, right - left, height);
    }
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
    ctx.setLineDash([]);
  }
  ctx.fillStyle = fill;
  ctx.strokeStyle = stroke;
  ctx.lineWidth = line_width;
}

/** The width an icon takes at the cell's left, its inset included, for a cell `h` high. */
function icon_width(h: number, zoom: number): number {
  return Math.min(ICON_SIZE * zoom, h - 2) + ICON_INSET * zoom * 2;
}

/** Paints `icon` at the left of the cell at `x`, `y` that is `h` high, centred on its middle. */
function paint_conditional_icon(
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

/**
 * How a cell draws a bar or an icon, as one object: the render worker and
 * the main thread's painter slot hold it (conditional-draw-slot.ts).
 */
export const conditionalDrawing = {
  paintDataBar: paint_data_bar,
  iconWidth: icon_width,
  paintConditionalIcon: paint_conditional_icon,
};

export type ConditionalDrawing = typeof conditionalDrawing;
