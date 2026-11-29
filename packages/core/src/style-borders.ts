import type { SelRect } from "./selection.js";
import { storeEngine } from "./store/engine-registry.js";
import { mergesOverlap } from "./store/ranges.js";
import type { CellBorder, CellStyle } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { BorderPreset } from "./types/grid.js";
import type { Theme } from "./types/render.js";
import type { Store } from "./types/store.js";

/** Edge cells above which side-only runs replace per-cell style reads. */
const BORDER_EDGE_LIMIT = 65_536;

/** Grid reads that border patches need; style actions supply them. */
export interface BorderPatchDeps {
  store: Store;
  theme: () => Theme;
  activeSheet: () => SheetId;
  merges: () => SelRect[];
  anchorCell: (row: number, col: number) => { row: number; col: number };
  toDataRow: (viewRow: number) => number;
}

type Border = NonNullable<CellStyle["border"]>;

type BorderEdge = "top" | "bottom" | "left" | "right";

type BorderSide = NonNullable<Border["top"]>;

type EdgePreset = Exclude<BorderPreset, "all" | "none">;

/** One anchor cell and the border edges it receives. */
interface BorderCell {
  row: number;
  col: number;
  border: Border;
}

/** Anchor cells keyed by data position so merged cells receive one border patch. */
class BorderTargets {
  readonly cells = new Map<string, BorderCell>();

  constructor(
    private readonly deps: BorderPatchDeps,
    private readonly side: BorderSide,
  ) {}

  add(row: number, col: number, edge: BorderEdge): void {
    const anchor = this.deps.anchorCell(row, col);
    const data_row = this.deps.toDataRow(anchor.row);
    const key = `${data_row}:${anchor.col}`;
    let target = this.cells.get(key);
    if (!target) {
      target = { row: data_row, col: anchor.col, border: {} };
      this.cells.set(key, target);
    }

    target.border[edge] = this.side;
  }
}

/** Build edge-only formatting patches, bounding reads for very large selections. */
export function selectionBorderPatches(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  preset: EdgePreset,
): DocumentOp[] {
  const side: BorderSide = {
    color: deps.theme().fg,
    width: preset === "thickOutside" ? 2 : 1,
    style: "solid",
  };
  const outside = preset === "outside" || preset === "thickOutside";
  const edge_count = rects.reduce(
    (count, rect) =>
      count +
      (outside || preset === "top" || preset === "bottom"
        ? (rect.c1 - rect.c0 + 1) * (outside ? 2 : 1)
        : 0) +
      (outside || preset === "left" || preset === "right"
        ? (rect.r1 - rect.r0 + 1) * (outside ? 2 : 1)
        : 0),
    0,
  );
  const targets = new BorderTargets(deps, side);

  return edge_count > BORDER_EDGE_LIMIT
    ? large_edge_borders(deps, rects, preset, outside, side, targets)
    : cell_borders(deps, rects, preset, outside, targets);
}

function large_edge_borders(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  preset: EdgePreset,
  outside: boolean,
  side: BorderSide,
  targets: BorderTargets,
): DocumentOp[] {
  const patches: DocumentOp[] = [];
  // Side-only borders replace existing borders without reading every edge cell.
  for (const rect of rects) {
    const edges = [
      ["top", rect.r0, rect.c0, rect.r0, rect.c1],
      ["bottom", rect.r1, rect.c0, rect.r1, rect.c1],
      ["left", rect.r0, rect.c0, rect.r1, rect.c0],
      ["right", rect.r0, rect.c1, rect.r1, rect.c1],
    ] as const;
    for (const [edge, r0, c0, r1, c1] of edges) {
      if (!outside && preset !== edge) continue;
      let strips: SelRect[] = [{ r0, c0, r1, c1 }];
      if (outside) {
        targets.add(r0, c0, edge);
        targets.add(r1, c1, edge);
        const horizontal = edge === "top" || edge === "bottom";
        const interior = horizontal
          ? { r0, c0: c0 + 1, r1, c1: c1 - 1 }
          : { r0: r0 + 1, c0, r1: r1 - 1, c1 };
        strips = interior.r0 <= interior.r1 && interior.c0 <= interior.c1 ? [interior] : [];
      }

      strips = subtract_merged_edges(deps, strips, edge, targets);
      for (const strip of strips) append_edge_runs(deps, patches, strip, edge, side);
    }
  }

  for (const target of targets.cells.values()) {
    patches.push(border_patch(deps.activeSheet(), target));
  }

  return patches;
}

function subtract_merged_edges(
  deps: BorderPatchDeps,
  strips: SelRect[],
  edge: BorderEdge,
  targets: BorderTargets,
): SelRect[] {
  for (const merge of deps.merges()) {
    const remainder: SelRect[] = [];
    for (const strip of strips) {
      if (!mergesOverlap(strip, merge)) {
        remainder.push(strip);
        continue;
      }

      targets.add(Math.max(strip.r0, merge.r0), Math.max(strip.c0, merge.c0), edge);
      if (strip.r0 === strip.r1) {
        if (strip.c0 < merge.c0) remainder.push({ ...strip, c1: merge.c0 - 1 });
        if (strip.c1 > merge.c1) remainder.push({ ...strip, c0: merge.c1 + 1 });
      } else {
        if (strip.r0 < merge.r0) remainder.push({ ...strip, r1: merge.r0 - 1 });
        if (strip.r1 > merge.r1) remainder.push({ ...strip, r0: merge.r1 + 1 });
      }
    }

    strips = remainder;
  }

  return strips;
}

function append_edge_runs(
  deps: BorderPatchDeps,
  patches: DocumentOp[],
  strip: SelRect,
  edge: BorderEdge,
  side: BorderSide,
): void {
  let start = deps.toDataRow(strip.r0);
  let previous = start;
  for (let row = strip.r0 + 1; row <= strip.r1 + 1; row++) {
    const next = row <= strip.r1 ? deps.toDataRow(row) : -1;
    if (row <= strip.r1 && next === previous + 1) {
      previous = next;
      continue;
    }

    patches.push({
      op: "setRangeStyle",
      range: {
        sheet: deps.activeSheet(),
        start: { row: start, col: strip.c0 },
        end: { row: previous, col: strip.c1 },
      },
      style: { border: { [edge]: side } },
    });

    start = next;
    previous = next;
  }
}

function cell_borders(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  preset: EdgePreset,
  outside: boolean,
  targets: BorderTargets,
): DocumentOp[] {
  for (const rect of rects) {
    if (outside || preset === "top")
      for (let col = rect.c0; col <= rect.c1; col++) targets.add(rect.r0, col, "top");
    if (outside || preset === "bottom")
      for (let col = rect.c0; col <= rect.c1; col++) targets.add(rect.r1, col, "bottom");
    if (outside || preset === "left")
      for (let row = rect.r0; row <= rect.r1; row++) targets.add(row, rect.c0, "left");
    if (outside || preset === "right")
      for (let row = rect.r0; row <= rect.r1; row++) targets.add(row, rect.c1, "right");
  }

  const cells = [...targets.cells.values()];
  const sheet = deps.activeSheet();
  const captured = storeEngine(deps.store)?.captureResolvedCells(sheet, cells);
  const merged = cells.map((cell, index) => ({
    ...cell,
    border: {
      ...(captured?.[index] ?? deps.store.getCell({ sheet, row: cell.row, col: cell.col })).style
        .border,
      ...cell.border,
    },
  }));

  const rows = border_runs(sheet, merged, false);
  const columns = border_runs(sheet, merged, true);
  return rows.length <= columns.length ? rows : columns;
}

function border_patch(
  sheet: SheetId,
  cell: BorderCell,
): Extract<DocumentOp, { op: "setRangeStyle" }> {
  return {
    op: "setRangeStyle",
    range: {
      sheet,
      start: { row: cell.row, col: cell.col },
      end: { row: cell.row, col: cell.col },
    },
    style: { border: cell.border },
  };
}

function border_runs(
  sheet: SheetId,
  cells: readonly BorderCell[],
  column_wise: boolean,
): DocumentOp[] {
  const sorted = [...cells].sort((a, b) =>
    column_wise ? a.col - b.col || a.row - b.row : a.row - b.row || a.col - b.col,
  );
  const result: DocumentOp[] = [];
  let previous: BorderCell | undefined;
  let signature = "";
  for (const cell of sorted) {
    const key = JSON.stringify(cell.border);
    const last = result[result.length - 1];
    if (
      previous &&
      key === signature &&
      last?.op === "setRangeStyle" &&
      (column_wise
        ? cell.col === previous.col && cell.row === previous.row + 1
        : cell.row === previous.row && cell.col === previous.col + 1)
    ) {
      last.range.end = { row: cell.row, col: cell.col };
    } else {
      result.push(border_patch(sheet, cell));
    }

    previous = cell;
    signature = key;
  }

  return result;
}

/**
 * The lines Format Cells' Border tab sets on a selection: each outer edge,
 * and the lines between its rows and between its columns. An absent edge
 * keeps the lines it has; `null` removes them.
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

/** Whether `edits` change any side of a cell whose sides lie on `edges`. */
function edits_reach(edits: BorderEdits, edges: CellEdges): boolean {
  return BORDER_EDGES.some((edge) => edge_edit(edits, edges, edge) !== undefined);
}

/**
 * `border` after `edits`, for a cell whose sides lie on `edges`: an outer
 * side takes its edge's edit, an inner side the inside line's. A border's
 * `all` becomes its four sides first, so one side can change alone.
 * Undefined when no line is left.
 */
export function editedBorder(
  border: Border | undefined,
  edits: BorderEdits,
  edges: CellEdges,
): Border | undefined {
  const result: Border = {};
  for (const edge of BORDER_EDGES) {
    const edit = edge_edit(edits, edges, edge);
    const side = edit === undefined ? (border?.[edge] ?? border?.all) : edit;
    if (side) result[edge] = side;
  }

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
    border_runs(sheet, edited, column_wise).map((patch) =>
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
  border: Border | undefined,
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
