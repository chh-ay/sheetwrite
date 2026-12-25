// What the store asks the engine about pivots: which sheets have pivots to
// compute, and how the answers of `pivotQuery` read. The engine's
// `store/pivots/questions.rs` writes them.

import type { CellScalar } from "../types/cell.js";
import type { Sheet } from "../types/document.js";
import type { PivotAxisLine } from "../types/pivot.js";

/** Info words of a cell path before the item fields: area, slot, axis, depth, page, item counts. */
const CELL_PATH_HEADER = 7;
/** The kinds of an axis line, by their code in the engine. */
const LINE_KINDS: readonly PivotAxisLine["kind"][] = ["item", "total", "blank"];

/**
 * Whether the engine computes pivots for `sheet`: its own, or the hidden
 * copies its charts and slicers read, whose pivots can be on other sheets.
 */
export function computesPivots(sheet: Sheet): boolean {
  return Boolean(
    sheet.pivots?.length ||
    sheet.slicers?.length ||
    sheet.charts?.some((chart) => chart.pivot !== undefined),
  );
}

/** A cell path's info words with each item's field, and the items' keys after them. */
export function splitCellPath(path: readonly CellScalar[]): {
  info: Uint32Array;
  keys: CellScalar[];
} {
  const words = CELL_PATH_HEADER + Number(path[5] ?? 0) + Number(path[6] ?? 0);
  return { info: Uint32Array.from(path.slice(0, words), Number), keys: path.slice(words) };
}

/** The lines of an axis; each leads with its kind, slot + 1 and item count. */
export function readAxisLines(words: readonly CellScalar[]): PivotAxisLine[] {
  const lines: PivotAxisLine[] = [];

  for (let at = 0; at < words.length;) {
    const [kind, slot, count] = [Number(words[at]), Number(words[at + 1]), Number(words[at + 2])];
    const start = at + 3;
    at = start + count;
    lines.push({
      kind: LINE_KINDS[kind] ?? "item",
      items: words.slice(start, at),
      value: slot === 0 ? null : slot - 1,
    });
  }

  return lines;
}
