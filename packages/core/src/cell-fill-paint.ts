/**
 * Excel's pattern and gradient cell fills on a 2D canvas. Only cells that have
 * one call in here, so a plain fill stays one `fillRect`.
 */

import type { PaintedGradient } from "./types/painted-style.js";
import type { PatternStyle } from "./types/style.js";

type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/** Side of a pattern tile, in CSS pixels; Excel's patterns repeat every 8 pixels. */
const TILE_SIZE = 8;

/**
 * Excel's patterns as 8 rows of 8 pixels; bit 0 is the leftmost pixel, and a
 * set bit draws in the pattern color, a clear one in the cell's background.
 */
const PATTERN_TILES: Readonly<Record<PatternStyle, readonly number[]>> = {
  darkGray: [0xbb, 0xee, 0xbb, 0xee, 0xbb, 0xee, 0xbb, 0xee],
  mediumGray: [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55],
  lightGray: [0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88],
  gray125: [0x88, 0x00, 0x22, 0x00, 0x88, 0x00, 0x22, 0x00],
  gray0625: [0x20, 0x00, 0x02, 0x00, 0x20, 0x00, 0x02, 0x00],
  darkHorizontal: [0x00, 0x00, 0xff, 0xff, 0x00, 0x00, 0xff, 0xff],
  darkVertical: [0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33],
  darkDown: [0x33, 0x66, 0xcc, 0x99, 0x33, 0x66, 0xcc, 0x99],
  darkUp: [0xcc, 0x66, 0x33, 0x99, 0xcc, 0x66, 0x33, 0x99],
  darkGrid: [0x99, 0x66, 0x66, 0x99, 0x99, 0x66, 0x66, 0x99],
  darkTrellis: [0xff, 0x66, 0xff, 0x99, 0xff, 0x66, 0xff, 0x99],
  lightHorizontal: [0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00],
  lightVertical: [0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22],
  lightDown: [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88],
  lightUp: [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11],
  lightGrid: [0x22, 0x22, 0xff, 0x22, 0x22, 0x22, 0xff, 0x22],
  lightTrellis: [0x88, 0x55, 0x22, 0x55, 0x88, 0x55, 0x22, 0x55],
};

/** Patterns a canvas keeps, by style and colors; a sheet uses a handful. */
const MAX_CACHED_PATTERNS = 64;
const patterns_by_canvas = new WeakMap<Ctx, Map<string, CanvasPattern | null>>();

function document_tile(): HTMLCanvasElement | null {
  if (typeof document !== "object") return null;
  const tile = document.createElement("canvas");
  tile.width = TILE_SIZE;
  tile.height = TILE_SIZE;
  return tile;
}

/** Draw the tile of `style` on `tile`; false when it has no 2D context. */
function draw_tile(
  tile: OffscreenCanvas | HTMLCanvasElement,
  style: PatternStyle,
  color: string,
  background: string | undefined,
): boolean {
  const tile_ctx = tile.getContext("2d");
  if (!tile_ctx) return false;
  if (background !== undefined) {
    tile_ctx.fillStyle = background;
    tile_ctx.fillRect(0, 0, TILE_SIZE, TILE_SIZE);
  }

  tile_ctx.fillStyle = color;
  const rows = PATTERN_TILES[style];
  for (let y = 0; y < TILE_SIZE; y++) {
    const bits = rows[y] ?? 0;
    for (let x = 0; x < TILE_SIZE; x++) {
      if ((bits >> x) & 1) tile_ctx.fillRect(x, y, 1, 1);
    }
  }
  return true;
}

/** The 8 × 8 tile of `style`, or null where no canvas can be made (no DOM, no OffscreenCanvas). */
function pattern_tile(
  style: PatternStyle,
  color: string,
  background: string | undefined,
): OffscreenCanvas | HTMLCanvasElement | null {
  const tile =
    typeof OffscreenCanvas === "function"
      ? new OffscreenCanvas(TILE_SIZE, TILE_SIZE)
      : document_tile();
  return tile && draw_tile(tile, style, color, background) ? tile : null;
}

/**
 * The tile of `style` as a PNG data URL, for a CSS background such as Format
 * Cells' Sample; null without a DOM canvas.
 */
export function patternTileUrl(
  style: PatternStyle,
  color: string,
  background: string | undefined,
): string | null {
  const tile = document_tile();
  return tile && draw_tile(tile, style, color, background) ? tile.toDataURL() : null;
}

/**
 * Fill a cell with Excel's `style` pattern in `color` over `background`; an
 * absent background leaves the gridded sheet showing between the pattern's
 * pixels. The pattern repeats from the canvas origin, so neighbouring cells
 * line up. Returns false when the canvas cannot make patterns.
 */
export function paintPatternFill(
  ctx: Ctx,
  style: PatternStyle,
  color: string,
  background: string | undefined,
  x: number,
  y: number,
  w: number,
  h: number,
): boolean {
  let patterns = patterns_by_canvas.get(ctx);
  if (!patterns) {
    patterns = new Map();
    patterns_by_canvas.set(ctx, patterns);
  }

  const key = `${style}|${color}|${background ?? ""}`;
  let pattern = patterns.get(key);
  if (pattern === undefined) {
    const tile =
      typeof ctx.createPattern === "function" ? pattern_tile(style, color, background) : null;
    pattern = tile && ctx.createPattern(tile, "repeat");
    if (patterns.size >= MAX_CACHED_PATTERNS) patterns.clear();
    patterns.set(key, pattern);
  }

  if (!pattern) return false;
  // Each tile pixel stays a crisp square at any device pixel ratio, as Excel draws it.
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = pattern;
  ctx.fillRect(x, y, w, h);
  ctx.imageSmoothingEnabled = true;
  return true;
}

function linear_gradient(
  ctx: Ctx,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  gradient: PaintedGradient,
): CanvasGradient {
  const fill = ctx.createLinearGradient(x0, y0, x1, y1);
  for (const stop of gradient.stops) fill.addColorStop(stop.position, stop.color);
  return fill;
}

/** Fill the polygon `points` (x, y pairs) with a linear gradient from (x0, y0) to (x1, y1). */
function fill_band(
  ctx: Ctx,
  gradient: PaintedGradient,
  points: readonly number[],
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): void {
  if (x0 === x1 && y0 === y1) return;
  ctx.fillStyle = linear_gradient(ctx, x0, y0, x1, y1, gradient);
  ctx.beginPath();
  ctx.moveTo(points[0] ?? 0, points[1] ?? 0);
  for (let index = 2; index < points.length; index += 2) {
    ctx.lineTo(points[index] ?? 0, points[index + 1] ?? 0);
  }
  ctx.closePath();
  ctx.fill();
}

/**
 * Fill a cell with Excel's Fill Effects gradient. A linear gradient runs at
 * its angle across the cell scaled to a unit square, so 45° runs corner to
 * corner as in Excel. A path gradient fills its inner rectangle with the
 * first color and shades from each of its edges out to the cell's edge.
 */
export function paintGradientFill(
  ctx: Ctx,
  gradient: PaintedGradient,
  x: number,
  y: number,
  w: number,
  h: number,
): void {
  if (gradient.type !== "path") {
    const radians = ((gradient.degree ?? 0) * Math.PI) / 180;
    const dx = Math.cos(radians);
    const dy = Math.sin(radians);
    const reach = (Math.abs(dx) + Math.abs(dy)) / 2;
    const cx = x + w / 2;
    const cy = y + h / 2;
    ctx.fillStyle = linear_gradient(
      ctx,
      cx - reach * dx * w,
      cy - reach * dy * h,
      cx + reach * dx * w,
      cy + reach * dy * h,
      gradient,
    );
    ctx.fillRect(x, y, w, h);
    return;
  }

  const left = x + Math.min(gradient.left ?? 0, gradient.right ?? 0) * w;
  const right = x + Math.max(gradient.left ?? 0, gradient.right ?? 0) * w;
  const top = y + Math.min(gradient.top ?? 0, gradient.bottom ?? 0) * h;
  const bottom = y + Math.max(gradient.top ?? 0, gradient.bottom ?? 0) * h;
  const first = gradient.stops[0];
  if (first && right > left && bottom > top) {
    ctx.fillStyle = first.color;
    ctx.fillRect(left, top, right - left, bottom - top);
  }

  const x_end = x + w;
  const y_end = y + h;
  fill_band(ctx, gradient, [x, y, x_end, y, right, top, left, top], 0, top, 0, y);
  fill_band(
    ctx,
    gradient,
    [x, y_end, x_end, y_end, right, bottom, left, bottom],
    0,
    bottom,
    0,
    y_end,
  );
  fill_band(ctx, gradient, [x, y, x, y_end, left, bottom, left, top], left, 0, x, 0);
  fill_band(ctx, gradient, [x_end, y, x_end, y_end, right, bottom, right, top], right, 0, x_end, 0);
}
