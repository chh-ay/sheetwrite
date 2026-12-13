/**
 * The lines Format Cells' Border tab draws: each outer edge of the selection
 * and the lines between its cells, applied to the cells' own borders. It
 * loads with the dialog.
 */

import type { SelRect } from "./selection.js";
import { storeEngine } from "./store/engine-registry.js";
import { BORDER_EDGE_LIMIT, type BorderPatchDeps, borderRuns } from "./style-borders.js";
import type { CellBorder, CellBorders, CellDiagonalBorder } from "./types/cell.js";
import type { DocumentOp } from "./types/document.js";

type BorderEdge = "top" | "bottom" | "left" | "right";

/**
 * The lines Format Cells' Border tab sets on a selection: each outer edge,
 * the lines between its rows and between its columns, and every cell's
 * diagonals. An absent edge keeps the lines it has; `null` removes them.
 */
export interface BorderEdits {
  readonly top?: CellBorder | null;
  readonly bottom?: CellBorder | null;
  readonly left?: CellBorder | null;
  readonly right?: CellBorder | null;
  /** The lines between the selection's rows. */
  readonly insideHorizontal?: CellBorder | null;
  /** The lines between the selection's columns. */
  readonly insideVertical?: CellBorder | null;
  /** Each selected cell's diagonal lines. */
  readonly diagonal?: CellDiagonalBorder | null;
}

/** Which sides of a cell lie on its selection's outer edges; the others are inside lines. */
export interface CellEdges {
  readonly top: boolean;
  readonly bottom: boolean;
  readonly left: boolean;
  readonly right: boolean;
}

const BORDER_EDGES: readonly BorderEdge[] = ["top", "bottom", "left", "right"];

/** The edit for a cell's `edge`: its edge's on the outside, the inside line's within. */
function edge_edit(
  edits: BorderEdits,
  edges: CellEdges,
  edge: BorderEdge,
): CellBorder | null | undefined {
  if (edges[edge]) return edits[edge];
  return edge === "top" || edge === "bottom" ? edits.insideHorizontal : edits.insideVertical;
}

/** Whether `edits` change any line of a cell whose sides lie on `edges`. */
function edits_reach(edits: BorderEdits, edges: CellEdges): boolean {
  return (
    edits.diagonal !== undefined ||
    BORDER_EDGES.some((edge) => edge_edit(edits, edges, edge) !== undefined)
  );
}

/**
 * `border` after `edits`, for a cell whose sides lie on `edges`: an outer
 * side takes its edge's edit, an inner side the inside line's, and the
 * diagonals take the diagonal edit. A border's `all` becomes its four sides
 * first, so one side can change alone. Undefined when no line is left.
 */
export function editedBorder(
  border: CellBorders | undefined,
  edits: BorderEdits,
  edges: CellEdges,
): CellBorders | undefined {
  const result: CellBorders = {};
  for (const edge of BORDER_EDGES) {
    const edit = edge_edit(edits, edges, edge);
    const side = edit === undefined ? (border?.[edge] ?? border?.all) : edit;
    if (side) result[edge] = side;
  }
  const diagonal = edits.diagonal === undefined ? border?.diagonal : edits.diagonal;
  if (diagonal) result.diagonal = diagonal;

  return Object.keys(result).length > 0 ? result : undefined;
}

/**
 * The patches that apply `edits` to the selected rectangles (view rows),
 * reading each cell's border so its other sides stay. A merged area counts as
 * one cell. Past `BORDER_EDGE_LIMIT` cells it sets whole bands instead of
 * reading cells, as the edge presets do for large selections: each band's
 * cells get the band's lines and lose their other sides.
 */
export function selectionBorderEditPatches(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  edits: BorderEdits,
): DocumentOp[] {
  const sheet = deps.activeSheet();
  const cell_count = rects.reduce(
    (count, rect) => count + (rect.r1 - rect.r0 + 1) * (rect.c1 - rect.c0 + 1),
    0,
  );
  if (cell_count > BORDER_EDGE_LIMIT) return band_border_patches(deps, rects, edits);

  const merges = deps.merges();
  const cells: Array<{ row: number; col: number; edges: CellEdges }> = [];
  const seen = new Set<string>();
  for (const rect of rects) {
    for (let row = rect.r0; row <= rect.r1; row++) {
      for (let col = rect.c0; col <= rect.c1; col++) {
        const span = merges.find(
          (merge) => row >= merge.r0 && row <= merge.r1 && col >= merge.c0 && col <= merge.c1,
        ) ?? { r0: row, c0: col, r1: row, c1: col };
        const anchor = deps.anchorCell(row, col);
        const data_row = deps.toDataRow(anchor.row);
        const key = `${data_row}:${anchor.col}`;
        if (seen.has(key)) continue;
        seen.add(key);
        const edges = {
          top: span.r0 <= rect.r0,
          bottom: span.r1 >= rect.r1,
          left: span.c0 <= rect.c0,
          right: span.c1 >= rect.c1,
        };
        if (edits_reach(edits, edges)) cells.push({ row: data_row, col: anchor.col, edges });
      }
    }
  }

  const captured = storeEngine(deps.store)?.captureResolvedCells(sheet, cells);
  const edited = cells.map((cell, index) => ({
    row: cell.row,
    col: cell.col,
    border:
      editedBorder(
        (captured?.[index] ?? deps.store.getCell({ sheet, row: cell.row, col: cell.col })).style
          .border,
        edits,
        cell.edges,
      ) ?? {},
  }));
  // A cell left with no line loses its border rather than keeping an empty one.
  const runs = (column_wise: boolean): DocumentOp[] =>
    borderRuns(sheet, edited, column_wise).map((patch) =>
      patch.op === "setRangeStyle" && Object.keys(patch.style?.border ?? {}).length === 0
        ? { ...patch, style: { border: undefined } }
        : patch,
    );
  const rows = runs(false);
  const columns = runs(true);
  return rows.length <= columns.length ? rows : columns;
}

/** Large selections: the corners, edges and inside of each rectangle as bands of one border each. */
function band_border_patches(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  edits: BorderEdits,
): DocumentOp[] {
  const patches: DocumentOp[] = [];
  for (const rect of rects) {
    const row_bands = [
      [rect.r0, rect.r0],
      [rect.r0 + 1, rect.r1 - 1],
      [rect.r1, rect.r1],
    ] as const;
    const col_bands = [
      [rect.c0, rect.c0],
      [rect.c0 + 1, rect.c1 - 1],
      [rect.c1, rect.c1],
    ] as const;
    const done = new Set<string>();
    for (const [r0, r1] of row_bands) {
      for (const [c0, c1] of col_bands) {
        if (r0 > r1 || c0 > c1 || done.has(`${r0}:${r1}:${c0}:${c1}`)) continue;
        done.add(`${r0}:${r1}:${c0}:${c1}`);
        const edges = {
          top: r0 === rect.r0,
          bottom: r1 === rect.r1,
          left: c0 === rect.c0,
          right: c1 === rect.c1,
        };
        if (!edits_reach(edits, edges)) continue;
        append_band(deps, patches, { r0, r1, c0, c1 }, editedBorder(undefined, edits, edges));
      }
    }
  }

  return patches;
}

/** One band's border as runs of consecutive data rows. */
function append_band(
  deps: BorderPatchDeps,
  patches: DocumentOp[],
  band: SelRect,
  border: CellBorders | undefined,
): void {
  let start = deps.toDataRow(band.r0);
  let previous = start;
  for (let row = band.r0 + 1; row <= band.r1 + 1; row++) {
    const next = row <= band.r1 ? deps.toDataRow(row) : -1;
    if (row <= band.r1 && next === previous + 1) {
      previous = next;
      continue;
    }

    patches.push({
      op: "setRangeStyle",
      range: {
        sheet: deps.activeSheet(),
        start: { row: start, col: band.c0 },
        end: { row: previous, col: band.c1 },
      },
      style: { border },
    });
    start = next;
    previous = next;
  }
}
