// The strip a scroll blit leaves `paintFrame` to paint: grown past a seam
// that cuts border strokes, and out to whole device pixels.

import type { RenderLayout } from "./types/render.js";
import type { VisibleWindowView } from "./types/store.js";

/** A rectangle of the canvas to paint, in CSS pixels. */
export interface PaintDamage {
  x: number;
  y: number;
  w: number;
  h: number;
  /**
   * The side of a scroll blit's exposed strip that meets the shifted pixels.
   * A border on a cell edge at that seam is a stroke the shift cut in half,
   * so a frame with borders grows the strip past it (`grown_strip`).
   */
  seam?: "left" | "right" | "top" | "bottom";
}

/**
 * How far a border stroke reaches past the cell edge it is drawn on: half of
 * the widest border (3 px) and a pixel of anti-aliasing, rounded up.
 */
const BORDER_REACH = 2;

/** Whether any cell of `view` draws a border. */
function frame_has_borders(view: VisibleWindowView, layout: RenderLayout): boolean {
  for (const style of view.styles) if (style.border) return true;
  for (const col of view.cols) if (layout.columns[col]?.cellStyle?.border) return true;
  return false;
}

/** The frame geometry a strip finds cell edges with. */
export interface StripGeometry {
  col_x: readonly number[];
  scroll_left: number;
  scroll_top: number;
  g: number;
  header_height: number;
  row_height: number;
  row_tops: ArrayLike<number> | undefined;
  row_heights: ArrayLike<number> | undefined;
  width: number;
  height: number;
}

/**
 * The strip `paintFrame` paints after a scroll blit that returned `strip`.
 * A frame with borders grows it past its seam (`grown_strip`). Then it grows
 * out to whole device pixels: a strip clipped inside a pixel, as at a zoomed
 * cell edge, would blend its paint into the shifted pixel there, which a full
 * repaint never shows.
 */
export function scrollStrip(
  strip: PaintDamage,
  view: VisibleWindowView,
  layout: RenderLayout,
  geometry: StripGeometry,
  dpr: number,
): PaintDamage {
  const grown =
    strip.seam !== undefined && frame_has_borders(view, layout)
      ? grown_strip(strip, strip.seam, view, geometry)
      : strip;
  const left = Math.floor(grown.x * dpr) / dpr;
  const top = Math.floor(grown.y * dpr) / dpr;
  return {
    x: left,
    y: top,
    w: Math.ceil((grown.x + grown.w) * dpr) / dpr - left,
    h: Math.ceil((grown.y + grown.h) * dpr) / dpr - top,
  };
}

/**
 * A scroll blit's strip grown past its seam to a cell edge that no stroke on
 * the seam reaches, with `BORDER_REACH` to spare on both sides. The shift
 * copied pixels that the last frame painted with the seam at the canvas or
 * gutter edge, where a border on it was half clipped; the grown strip
 * repaints those strokes whole, and every cell it crosses, so it matches a
 * full repaint. Without such an edge the strip grows to the whole body.
 */
function grown_strip(
  strip: PaintDamage,
  seam: NonNullable<PaintDamage["seam"]>,
  view: VisibleWindowView,
  geometry: StripGeometry,
): PaintDamage {
  const { col_x, scroll_left, scroll_top, g, header_height, row_height } = geometry;
  const edges: number[] = [];
  if (seam === "left" || seam === "right") {
    for (const col of view.cols) {
      edges.push(col_x[col]! - scroll_left + g, col_x[col + 1]! - scroll_left + g);
    }
  } else {
    for (let ri = 0; ri < view.rows.end - view.rows.start; ri++) {
      const row = view.rows.start + ri;
      const top =
        header_height +
        (geometry.row_tops !== undefined ? geometry.row_tops[ri]! : row * row_height) -
        scroll_top;
      edges.push(top, top + (geometry.row_heights?.[ri] ?? row_height));
    }
  }
  switch (seam) {
    case "left": {
      let x = g;
      for (const edge of edges) {
        if (edge + BORDER_REACH <= strip.x - BORDER_REACH) x = Math.max(x, edge + BORDER_REACH);
      }
      return { ...strip, x, w: strip.x + strip.w - x };
    }
    case "right": {
      let right = geometry.width;
      for (const edge of edges) {
        if (edge - BORDER_REACH >= strip.x + strip.w + BORDER_REACH) {
          right = Math.min(right, edge - BORDER_REACH);
        }
      }
      return { ...strip, w: right - strip.x };
    }
    case "top": {
      let y = header_height;
      for (const edge of edges) {
        if (edge + BORDER_REACH <= strip.y - BORDER_REACH) y = Math.max(y, edge + BORDER_REACH);
      }
      return { ...strip, y, h: strip.y + strip.h - y };
    }
    case "bottom": {
      let bottom = geometry.height;
      for (const edge of edges) {
        if (edge - BORDER_REACH >= strip.y + strip.h + BORDER_REACH) {
          bottom = Math.min(bottom, edge - BORDER_REACH);
        }
      }
      return { ...strip, h: bottom - strip.y };
    }
  }
}
