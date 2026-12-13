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
    if (over.border.diagonal !== undefined) border.diagonal = over.border.diagonal;
    next.border = border;
  }
  return next;
}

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
    const next_styles = [...styles];
    const merged = new Map<CellStyle, Map<number, number>>();
    let next_ids: Uint32Array | null = null;
    for (let row = rows.start; row < rows.end; row++) {
      const data_row = toDataRow(row);
      for (const region of regions) {
        const { start, end } = region.range;
        if (data_row < start.row || data_row > end.row) continue;
        for (let index = 0; index < cols.length; index++) {
          const col = cols[index]!;
          if (col < start.col || col > end.col) continue;
          const style = region.styleAt(data_row - start.row, col - start.col);
          if (style === null) continue;

          const cell = (row - rows.start) * cols.length + index;
          const base = style_ids[cell]!;
          let by_base = merged.get(style);
          if (by_base === undefined) merged.set(style, (by_base = new Map()));
          let id = by_base.get(base);
          if (id === undefined) {
            id = next_styles.push(layered(style, styles[base] ?? {})) - 1;
            by_base.set(base, id);
          }
          (next_ids ??= style_ids.slice())[cell] = id;
        }
      }
    }
    return next_ids ? { ...view, styleIds: next_ids, styles: next_styles } : view;
  };
}
