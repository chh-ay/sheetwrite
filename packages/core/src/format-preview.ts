/**
 * The Format Cells preview: while the dialog is open, the selected cells show
 * the format OK would apply. It changes only the window the grid paints, never
 * the document, so Cancel leaves nothing to undo. It loads with the dialog.
 */

import type { PaintedWindowTransform } from "./read-window-controller.js";
import type { SelRect } from "./selection.js";
import { type BorderEdits, editedBorder } from "./style-borders.js";
import type { CellStyle } from "./types/cell.js";

/** Bits for the edges of the selected rectangles a cell lies on. */
const TOP = 1;
const BOTTOM = 2;
const LEFT = 4;
const RIGHT = 8;
/** One more than the largest edge mask, so a style id and a mask make one key. */
const EDGE_KEYS = 16;

/** The edges of `rects` the cell at view row `row`, column `col` lies on, or -1 outside them. */
function edges_at(rects: readonly SelRect[], row: number, col: number): number {
  let edges = -1;
  for (const rect of rects) {
    if (row < rect.r0 || row > rect.r1 || col < rect.c0 || col > rect.c1) continue;
    edges =
      Math.max(edges, 0) |
      (row === rect.r0 ? TOP : 0) |
      (row === rect.r1 ? BOTTOM : 0) |
      (col === rect.c0 ? LEFT : 0) |
      (col === rect.c1 ? RIGHT : 0);
  }
  return edges;
}

/**
 * A transform of painted windows that shows `change` on the cells of `rects`
 * (view rows), as OK applies it: the style merges into each cell's style,
 * and the Border tab's edits change each cell's outer and inside lines.
 */
export function formatPreview(
  rects: readonly SelRect[],
  change: { readonly style: Partial<CellStyle>; readonly borders: BorderEdits | null },
): PaintedWindowTransform {
  const { borders } = change;
  const preview_style = (base: CellStyle, edges: number): CellStyle => {
    const next: CellStyle = { ...base, ...change.style };
    if (borders === null) return next;
    next.border = editedBorder(base.border, borders, {
      top: (edges & TOP) !== 0,
      bottom: (edges & BOTTOM) !== 0,
      left: (edges & LEFT) !== 0,
      right: (edges & RIGHT) !== 0,
    });
    return next;
  };

  return (view) => {
    const { rows, cols, styleIds: style_ids, styles } = view;
    const preview_ids = new Map<number, number>();
    const next_styles = [...styles];
    let next_ids: Uint32Array | null = null;
    for (let row = rows.start; row < rows.end; row++) {
      for (let index = 0; index < cols.length; index++) {
        const edges = edges_at(rects, row, cols[index]!);
        if (edges < 0) continue;

        const cell = (row - rows.start) * cols.length + index;
        const base = style_ids[cell]!;
        const key = base * EDGE_KEYS + edges;
        let id = preview_ids.get(key);
        if (id === undefined) {
          id = next_styles.push(preview_style(styles[base] ?? {}, edges)) - 1;
          preview_ids.set(key, id);
        }
        const ids = next_ids ?? (next_ids = style_ids.slice());
        ids[cell] = id;
      }
    }
    return next_ids ? { ...view, styleIds: next_ids, styles: next_styles } : view;
  };
}
