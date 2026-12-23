// The strip a scroll blit leaves `paintFrame` to paint: grown past a seam
// that cuts border strokes, and out to whole device pixels.

import { cellLook } from "./cell-look.js";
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
  /** Whether this is a blit's far-edge band (`farEdgeBand`), which needs no band of its own. */
  farEdge?: true;
}

/**
 * How far a border stroke reaches past the cell edge it is drawn on: half of
 * the widest border (3 px) and a pixel of anti-aliasing, rounded up.
 */
const BORDER_REACH = 2;

/** Whether any cell of `view` draws a border. */
function frame_has_borders(view: VisibleWindowView, layout: RenderLayout): boolean {
  for (const style of view.styles) if (style.border) return true;
  for (const col of view.cols) if (cellLook(layout.columns[col]).border) return true;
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
 * The band of the row or column that crosses the edge a scroll blit moved
 * pixels toward, after the blit that returned `strip`: the region's bottom
 * when the strip is at its top, its top when at its bottom, and so for the
 * sides. A glyph across that edge was copied from where the last frame drew
 * it whole, but Chromium draws a glyph cut by the canvas's or the clip's
 * edge differently, so the band paints again as a full repaint would draw it.
 * `undefined` when no row or column crosses the edge. `pane` is the clip of
 * the pane the blit moved, as `paintFrame` takes it. The band has a seam on
 * its inner side, so `scrollStrip` grows it past border strokes there.
 * Cells run on under the row gutter, which paints over them, so no glyph is
 * cut at the gutter's edge and a scroll to the right needs no band.
 */
export function farEdgeBand(
  strip: PaintDamage,
  view: VisibleWindowView,
  geometry: StripGeometry,
  pane?: PaintDamage,
): PaintDamage | undefined {
  const { col_x, scroll_left, scroll_top, g, header_height, row_height } = geometry;
  const left = pane?.x ?? 0;
  const top = pane?.y ?? 0;
  const right = pane ? pane.x + pane.w : geometry.width;
  const bottom = pane ? pane.y + pane.h : geometry.height;
  let band: PaintDamage | undefined;
  if (strip.seam === "top" || strip.seam === "bottom") {
    const edge = strip.seam === "top" ? Math.max(top, header_height) : bottom;
    for (let ri = 0; ri < view.rows.end - view.rows.start; ri++) {
      const row_top =
        header_height +
        (geometry.row_tops?.[ri] ?? (view.rows.start + ri) * row_height) -
        scroll_top;
      const row_bottom = row_top + (geometry.row_heights?.[ri] ?? row_height);
      if (row_top >= edge || row_bottom <= edge) continue;
      band =
        strip.seam === "top"
          ? { x: left, y: edge, w: right - left, h: row_bottom - edge, seam: "bottom" }
          : { x: left, y: row_top, w: right - left, h: edge - row_top, seam: "top" };
      break;
    }
  } else if (strip.seam === "right") {
    for (const col of view.cols) {
      const col_left = col_x[col]! - scroll_left + g;
      const col_right = col_x[col + 1]! - scroll_left + g;
      if (col_left >= right || col_right <= right) continue;
      band = { x: col_left, y: top, w: right - col_left, h: bottom - top, seam: "left" };
      break;
    }
  }
  return band && { ...band, farEdge: true };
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
