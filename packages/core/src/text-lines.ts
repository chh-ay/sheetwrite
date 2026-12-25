// Where the lines of a cell's text are from top to bottom, for the painter and the cell editor.

import type { PaintedVerticalAlign } from "./types/painted-style.js";

export const FONT_PX_RE = /(\d+(?:\.\d+)?)px/;

/** Gap between a top- or bottom-aligned text block and the cell edge, unzoomed. */
export const VERTICAL_TEXT_PAD = 2;

/** A text line's height, in ems of its font size. */
export const LINE_HEIGHT_EM = 1.2;

/**
 * Top edge of a text block `block_height` tall inside a cell at `y` of height
 * `h`. A block taller than the cell is top-anchored whatever the alignment, so
 * its first lines stay readable.
 */
export function textBlockTop(
  vertical_align: PaintedVerticalAlign,
  y: number,
  h: number,
  block_height: number,
  zoom: number,
): number {
  const free = h - block_height;
  if (free <= 0) return y;
  const pad = Math.min(VERTICAL_TEXT_PAD * zoom, free / 2);
  if (vertical_align === "top") return y + pad;
  if (vertical_align === "bottom") return y + free - pad;
  return y + free / 2;
}

/** Where the grid paints `lines` lines of text in `font` in a cell of height `h`, from its top. */
export function paintedLines(
  font: string,
  vertical_align: PaintedVerticalAlign,
  h: number,
  lines: number,
  zoom: number,
): { top: number; lineHeight: number } {
  const line_height = Number.parseFloat(FONT_PX_RE.exec(font)?.[1] ?? "13") * LINE_HEIGHT_EM;
  return {
    top: textBlockTop(vertical_align, 0, h, lines * line_height, zoom),
    lineHeight: line_height,
  };
}
