// The row selection column's checkboxes (`GridOptions.rowSelection`), drawn in
// the row header by `canvas-paint.ts` on the main thread and in the render
// worker alike, so this module draws on a 2D context only.

import type { Theme } from "./types/render.js";

/** The largest box, in CSS pixels: the check size of the chrome's checkboxes at a 13 px body. */
const MAX_BOX = 16;
/** Room the box leaves around itself in its column and its row. */
const BOX_MARGIN = 6;
const CORNER_RADIUS = 3;
const FOCUS_GAP = 2;
const FOCUS_WIDTH = 2;

/** The box's side for a column `width` wide and a row `height` tall. */
export function checkBoxSize(width: number, height: number): number {
  return Math.max(0, Math.min(MAX_BOX, width - 2 * BOX_MARGIN, height - BOX_MARGIN));
}

function rounded_square(
  ctx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D,
  x: number,
  y: number,
  side: number,
  radius: number,
): void {
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.arcTo(x + side, y, x + side, y + side, radius);
  ctx.arcTo(x + side, y + side, x, y + side, radius);
  ctx.arcTo(x, y + side, x, y, radius);
  ctx.arcTo(x, y, x + side, y, radius);
  ctx.closePath();
}

/**
 * Draw a checkbox centred on (`cx`, `cy`): `state` 0 is empty, 1 checked and
 * 2 mixed. A checked or mixed box is the accent with its mark in the
 * background colour, which reads on the accent in both themes, as the
 * chrome's checkboxes do. With `focused`, a focus ring in the selection's
 * colour surrounds it.
 */
export function paintRowCheck(
  ctx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D,
  theme: Theme,
  cx: number,
  cy: number,
  side: number,
  state: number,
  focused: boolean,
): void {
  if (side <= 0) return;
  const x = Math.round(cx - side / 2) + 0.5;
  const y = Math.round(cy - side / 2) + 0.5;
  ctx.save();
  ctx.lineWidth = 1;
  rounded_square(ctx, x, y, side - 1, CORNER_RADIUS);
  if (state === 0) {
    ctx.fillStyle = theme.bg;
    ctx.fill();
    ctx.strokeStyle = theme.headerFg;
    ctx.stroke();
  } else {
    ctx.fillStyle = theme.accent;
    ctx.fill();
    ctx.strokeStyle = theme.bg;
    ctx.lineWidth = Math.max(1.5, side / 8);
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    if (state === 1) {
      ctx.moveTo(x + side * 0.22, y + side * 0.52);
      ctx.lineTo(x + side * 0.42, y + side * 0.72);
      ctx.lineTo(x + side * 0.76, y + side * 0.3);
    } else {
      ctx.moveTo(x + side * 0.25, y + (side - 1) / 2);
      ctx.lineTo(x + side * 0.75, y + (side - 1) / 2);
    }
    ctx.stroke();
  }
  if (focused) {
    ctx.lineWidth = FOCUS_WIDTH;
    ctx.strokeStyle = theme.selectionBorder;
    const out = FOCUS_GAP + FOCUS_WIDTH / 2;
    rounded_square(ctx, x - out, y - out, side - 1 + 2 * out, CORNER_RADIUS + out);
    ctx.stroke();
  }
  ctx.restore();
}
