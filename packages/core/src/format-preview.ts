/**
 * The Format Cells preview: while the dialog is open, the selected cells show
 * the format OK would apply. It changes only the window the grid paints, never
 * the document, so Cancel leaves nothing to undo. It loads with the dialog.
 */

import { type BorderEdits, borderChange } from "./border-edits.js";
import { changedLook } from "./changed-look.js";
import { PLAIN_LOOK } from "./plain-look.js";
import type { PaintedWindowTransform } from "./read-window-controller.js";
import type { SelRect } from "./selection.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Style } from "./types/style.js";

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
 * (view rows), as OK applies it: the style changes each cell's look, and the
 * Border tab's edits each cell's outer and inside lines.
 */
export function formatPreview(
  rects: readonly SelRect[],
  { style, borders }: { readonly style: Style; readonly borders: BorderEdits | null },
  look_of: (style: Style) => PaintedStyle,
): PaintedWindowTransform {
  const changes = new Map<number, { readonly change: Style; readonly look: PaintedStyle }>();
  const change_at = (edges: number) => {
    let known = changes.get(edges);
    if (known === undefined) {
      const lines =
        borders &&
        borderChange(borders, {
          top: (edges & TOP) !== 0,
          bottom: (edges & BOTTOM) !== 0,
          left: (edges & LEFT) !== 0,
          right: (edges & RIGHT) !== 0,
        });
      const change = lines === null ? style : { ...style, borders: lines };
      known = { change, look: look_of(change) };
      changes.set(edges, known);
    }
    return known;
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
          const { change, look } = change_at(edges);
          id = next_styles.push(changedLook(styles[base] ?? PLAIN_LOOK, change, look)) - 1;
          preview_ids.set(key, id);
        }
        const ids = next_ids ?? (next_ids = style_ids.slice());
        ids[cell] = id;
      }
    }
    return next_ids ? { ...view, styleIds: next_ids, styles: next_styles } : view;
  };
}
