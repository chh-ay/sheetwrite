import type { MergeRect } from "./canvas-paint.js";
import type { AnchorCell, SelRect } from "./selection.js";
import { mergesOverlap } from "./store/ranges.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { BorderPreset } from "./types/grid.js";
import type { Border, Borders } from "./types/style.js";

/** Grid reads that border patches need; style actions supply them. */
export interface BorderPatchDeps {
  activeSheet: () => SheetId;
  /** In view rows. */
  shownMerges: () => readonly MergeRect[];
  anchorCell: (row: number, col: number) => AnchorCell;
  toDataRow: (viewRow: number) => number;
}

export type BorderEdge = "top" | "bottom" | "left" | "right";

type EdgePreset = Exclude<BorderPreset, "all" | "none">;

/** One cell and the lines that change on it. */
export interface BorderCell {
  row: number;
  col: number;
  borders: Borders;
}

const NO_LINE: Border = { style: "none" };

/** Takes every line of a cell away, its diagonals too. */
export const NO_BORDERS: Borders = {
  left: NO_LINE,
  right: NO_LINE,
  top: NO_LINE,
  bottom: NO_LINE,
  diagonal: { line: NO_LINE, up: false, down: false },
};

/** Cells keyed by data position, so a merged area gets its lines at its first cell. */
class BorderTargets {
  readonly cells = new Map<string, BorderCell>();

  constructor(
    private readonly deps: BorderPatchDeps,
    private readonly line: Border,
  ) {}

  add(row: number, col: number, edge: BorderEdge): void {
    const anchor = this.deps.anchorCell(row, col);
    const key = `${anchor.dataRow}:${anchor.col}`;
    let target = this.cells.get(key);
    if (!target) {
      target = { row: anchor.dataRow, col: anchor.col, borders: {} };
      this.cells.set(key, target);
    }

    target.borders[edge] = this.line;
  }
}

/** The patches that draw `preset` around each selected rectangle. Other lines stay. */
export function selectionBorderPatches(
  deps: BorderPatchDeps,
  rects: readonly SelRect[],
  preset: EdgePreset,
): DocumentOp[] {
  const line: Border = { style: preset === "thickOutside" ? "medium" : "thin" };
  const outside = preset === "outside" || preset === "thickOutside";
  const targets = new BorderTargets(deps, line);
  const patches: DocumentOp[] = [];

  for (const rect of rects) {
    const edges = [
      ["top", rect.r0, rect.c0, rect.r0, rect.c1],
      ["bottom", rect.r1, rect.c0, rect.r1, rect.c1],
      ["left", rect.r0, rect.c0, rect.r1, rect.c0],
      ["right", rect.r0, rect.c1, rect.r1, rect.c1],
    ] as const;
    for (const [edge, r0, c0, r1, c1] of edges) {
      if (!outside && preset !== edge) continue;

      for (const strip of subtract_merged_edges(deps, [{ r0, c0, r1, c1 }], edge, targets)) {
        for (const range of dataRanges(deps, strip)) {
          patches.push({ op: "setRangeStyle", range, style: { borders: { [edge]: line } } });
        }
      }
    }
  }

  return [...patches, ...borderRuns(deps.activeSheet(), [...targets.cells.values()], false)];
}

function subtract_merged_edges(
  deps: BorderPatchDeps,
  strips: SelRect[],
  edge: BorderEdge,
  targets: BorderTargets,
): SelRect[] {
  for (const merge of deps.shownMerges()) {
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

/** The data cells of a rectangle of view rows, as ranges of consecutive rows. */
export function dataRanges(
  deps: Pick<BorderPatchDeps, "activeSheet" | "toDataRow">,
  { r0, c0, r1, c1 }: SelRect,
): Extract<DocumentOp, { op: "setRangeStyle" }>["range"][] {
  const sheet = deps.activeSheet();
  const ranges = [];
  let start = deps.toDataRow(r0);
  let previous = start;
  for (let row = r0 + 1; row <= r1 + 1; row++) {
    const next = row <= r1 ? deps.toDataRow(row) : -1;
    if (row <= r1 && Math.abs(next - previous) === 1) {
      previous = next;
      continue;
    }

    ranges.push({
      sheet,
      start: { row: Math.min(start, previous), col: c0 },
      end: { row: Math.max(start, previous), col: c1 },
    });
    start = next;
    previous = next;
  }
  return ranges;
}

/** The changes of `cells` as runs with the same lines, along rows or down columns. */
export function borderRuns(
  sheet: SheetId,
  cells: readonly BorderCell[],
  column_wise: boolean,
): DocumentOp[] {
  const sorted = [...cells].sort((a, b) =>
    column_wise ? a.col - b.col || a.row - b.row : a.row - b.row || a.col - b.col,
  );
  const result: Extract<DocumentOp, { op: "setRangeStyle" }>[] = [];
  let previous: BorderCell | undefined;
  let signature = "";
  for (const cell of sorted) {
    const key = JSON.stringify(cell.borders);
    const { row, col, borders } = cell;
    const last = result.at(-1);
    const goes_on =
      previous !== undefined &&
      key === signature &&
      (column_wise
        ? col === previous.col && row === previous.row + 1
        : row === previous.row && col === previous.col + 1);
    if (goes_on && last) last.range.end = { row, col };
    else {
      const range = { sheet, start: { row, col }, end: { row, col } };
      result.push({ op: "setRangeStyle", range, style: { borders } });
    }

    previous = cell;
    signature = key;
  }

  return result;
}
