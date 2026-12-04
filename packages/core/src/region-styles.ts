/**
 * Styles that belong to a region of cells rather than to the cells, as
 * Excel's table and PivotTable styles do: the region draws them under the
 * cells' own formats, so a fill or a border the user set wins. They change
 * only the window the grid paints, never the document.
 */

import { parseRgbColor } from "./color-contrast.js";
import type { PaintedWindowTransform } from "./read-window-controller.js";
import type { CellBorders, CellStyle } from "./types/cell.js";
import type { Range } from "./types/coordinates.js";
import type { Theme } from "./types/render.js";

/** The Office theme's Accent 1, the colour of Excel's default table and PivotTable styles. */
export const OFFICE_ACCENT_1 = "#4472c4";

/**
 * `color` tinted `amount` of the way toward the grid's background, so a
 * style reads in a light and a dark theme alike. On a white background it
 * is Excel's tint: 0.8 is "Lighter 80%".
 */
export function themeTint(color: string, theme: Theme, amount: number): string {
  const from = parseRgbColor(color);
  const to = parseRgbColor(theme.bg);
  if (from === undefined || to === undefined) return color;
  const channel = (start: number, end: number) =>
    Math.round(start + (end - start) * amount)
      .toString(16)
      .padStart(2, "0");
  return `#${channel(from.red, to.red)}${channel(from.green, to.green)}${channel(from.blue, to.blue)}`;
}

/** A rectangle of a sheet drawn in a region style. */
export interface StyledRegion {
  /** The region's cells, in data rows. */
  readonly range: Range;
  /**
   * The style of the cell `rowOffset` rows and `colOffset` columns from the
   * region's top-left cell, or null for none. Equal styles should be the same
   * object, so the window keeps one style for them.
   */
  styleAt(rowOffset: number, colOffset: number): CellStyle | null;
  /**
   * The styles of one row's cells, by column offset, when the region's rows
   * repeat (a table's bands): a window then reads each cell's style by index.
   */
  rowAt?(rowOffset: number): readonly (CellStyle | null)[];
}

/** `under` with `over` on top, side by side for the borders. */
function layered(under: CellStyle, over: CellStyle): CellStyle {
  const next: CellStyle = { ...under, ...over };
  if (under.border !== undefined && over.border !== undefined) {
    const border: CellBorders = { ...under.border };
    for (const side of ["top", "right", "bottom", "left"] as const) {
      const own = over.border[side] ?? over.border.all;
      if (own !== undefined) border[side] = own;
    }
    next.border = border;
  }
  return next;
}

/**
 * Each region style over each cell style, kept for as long as both are: the
 * windows a scroll or repaint reads keep reusing the same layered styles
 * instead of building them again.
 */
const layers = new WeakMap<CellStyle, WeakMap<CellStyle, CellStyle>>();

function layer_of(region_style: CellStyle, own: CellStyle): CellStyle {
  let by_own = layers.get(region_style);
  if (by_own === undefined) layers.set(region_style, (by_own = new WeakMap()));
  let layer = by_own.get(own);
  if (layer === undefined) by_own.set(own, (layer = layered(region_style, own)));
  return layer;
}

const NO_STYLE: CellStyle = {};

/**
 * A transform that draws `regions` of the active sheet under the cells' own
 * styles. `toDataRow` maps the window's view rows to data rows, so a sorted
 * or filtered view keeps each cell's place in its region.
 */
export function regionStylesTransform(
  regions: readonly StyledRegion[],
  toDataRow: (viewRow: number) => number,
): PaintedWindowTransform | null {
  if (regions.length === 0) return null;
  return (view) => {
    const { rows, cols, styleIds: style_ids, styles } = view;
    let next_styles: CellStyle[] | null = null;
    let next_ids: Uint32Array | null = null;
    // This window's id of each region style over each cell style id.
    const window_ids = new Map<CellStyle, number[]>();
    // Neighbouring cells mostly share their region style.
    let last_style: CellStyle | null = null;
    let last_ids: number[] = [];
    for (let row = rows.start; row < rows.end; row++) {
      const data_row = toDataRow(row);
      const row_cell = (row - rows.start) * cols.length;
      for (const region of regions) {
        const { start, end } = region.range;
        if (data_row < start.row || data_row > end.row) continue;
        const row_offset = data_row - start.row;
        const row_styles = region.rowAt?.(row_offset);
        for (let index = 0; index < cols.length; index++) {
          const col = cols[index]!;
          if (col < start.col || col > end.col) continue;
          const style =
            row_styles !== undefined
              ? (row_styles[col - start.col] ?? null)
              : region.styleAt(row_offset, col - start.col);
          if (style === null) continue;

          if (style !== last_style) {
            last_style = style;
            let ids = window_ids.get(style);
            if (ids === undefined) window_ids.set(style, (ids = []));
            last_ids = ids;
          }
          const cell = row_cell + index;
          const base = style_ids[cell]!;
          let id = last_ids[base];
          if (id === undefined) {
            next_styles ??= styles.slice();
            id = next_styles.push(layer_of(style, styles[base] ?? NO_STYLE)) - 1;
            last_ids[base] = id;
          }
          (next_ids ??= style_ids.slice())[cell] = id;
        }
      }
    }
    return next_ids && next_styles ? { ...view, styleIds: next_ids, styles: next_styles } : view;
  };
}
