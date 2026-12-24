/**
 * The lines Format Cells' Border tab draws: each outer edge of the selection
 * and the lines between its cells, applied to the cells' own borders. It
 * loads with the dialog.
 */

import type { SelRect } from "./selection.js";
import {
  type BorderCell,
  type BorderEdge,
  type BorderPatchDeps,
  borderRuns,
  dataRanges,
} from "./style-borders.js";
import type { DocumentOp } from "./types/document.js";
import type { Border, Borders, DiagonalBorder } from "./types/style.js";

/**
 * The lines Format Cells' Border tab sets on a selection: each outer edge,
 * the lines between its rows and between its columns, and every cell's
 * diagonals. An absent edge keeps the lines it has; the line `none` removes them.
 */
export interface BorderEdits {
  readonly top?: Border;
  readonly bottom?: Border;
  readonly left?: Border;
  readonly right?: Border;
  /** The lines between the selection's rows. */
  readonly insideHorizontal?: Border;
  /** The lines between the selection's columns. */
  readonly insideVertical?: Border;
  /** Each selected cell's diagonal lines. */
  readonly diagonal?: DiagonalBorder;
}

/** Which sides of a cell lie on its selection's outer edges; the others are inside lines. */
export type CellEdges = Readonly<Record<BorderEdge, boolean>>;

const BORDER_EDGES: readonly BorderEdge[] = ["top", "bottom", "left", "right"];

/** Cells above which whole bands are set, and merged areas count cell by cell. */
const CELL_LIMIT = 65_536;

/** What `edits` change on a cell whose sides lie on `edges`; null when nothing. */
export function borderChange(edits: BorderEdits, edges: CellEdges): Borders | null {
  const change: Borders = {};
  for (const edge of BORDER_EDGES) {
    const inside =
      edge === "top" || edge === "bottom" ? edits.insideHorizontal : edits.insideVertical;
    const line = edges[edge] ? edits[edge] : inside;
    if (line !== undefined) change[edge] = line;
  }
  if (edits.diagonal !== undefined) change.diagonal = edits.diagonal;

  return Object.keys(change).length > 0 ? change : null;
}

/**
 * The patches that apply `edits` to the selected rectangles (view rows). A merged area
 * counts as one cell.
 */
export function selectionBorderEditPatches(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  edits: BorderEdits,
): DocumentOp[] {
  const cell_count = rects.reduce(
    (count, rect) => count + (rect.r1 - rect.r0 + 1) * (rect.c1 - rect.c0 + 1),
    0,
  );
  const merges = deps.merges();
  if (merges.length === 0 || cell_count > CELL_LIMIT) {
    return rects.flatMap((rect) => band_patches(deps, rect, edits));
  }

  const cells = new Map<string, BorderCell>();
  for (const rect of rects) {
    for (let row = rect.r0; row <= rect.r1; row++) {
      for (let col = rect.c0; col <= rect.c1; col++) {
        const anchor = deps.anchorCell(row, col);
        const data_row = deps.toDataRow(anchor.row);
        const key = `${data_row}:${anchor.col}`;
        if (cells.has(key)) continue;

        const span = merges.find(
          (merge) => row >= merge.r0 && row <= merge.r1 && col >= merge.c0 && col <= merge.c1,
        ) ?? { r0: row, c0: col, r1: row, c1: col };
        const borders = borderChange(edits, {
          top: span.r0 <= rect.r0,
          bottom: span.r1 >= rect.r1,
          left: span.c0 <= rect.c0,
          right: span.c1 >= rect.c1,
        });
        if (borders) cells.set(key, { row: data_row, col: anchor.col, borders });
      }
    }
  }

  const sheet = deps.activeSheet();
  const rows = borderRuns(sheet, [...cells.values()], false);
  const columns = borderRuns(sheet, [...cells.values()], true);
  return rows.length <= columns.length ? rows : columns;
}

/** The corners, edges and inside of a rectangle, each with its own lines. */
function band_patches(deps: BorderPatchDeps, rect: SelRect, edits: BorderEdits): DocumentOp[] {
  const patches: DocumentOp[] = [];
  for (const [r0, r1] of bands(rect.r0, rect.r1)) {
    for (const [c0, c1] of bands(rect.c0, rect.c1)) {
      const borders = borderChange(edits, {
        top: r0 === rect.r0,
        bottom: r1 === rect.r1,
        left: c0 === rect.c0,
        right: c1 === rect.c1,
      });
      if (borders === null) continue;

      for (const range of dataRanges(deps, { r0, c0, r1, c1 })) {
        patches.push({ op: "setRangeStyle", range, style: { borders } });
      }
    }
  }
  return patches;
}

/** The first line, those between, and the last. */
function bands(first: number, last: number): [number, number][] {
  if (first === last) return [[first, last]];
  const between: [number, number][] = last - first > 1 ? [[first + 1, last - 1]] : [];
  return [[first, first], ...between, [last, last]];
}
