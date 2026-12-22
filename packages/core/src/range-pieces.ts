// The parts of a saved range that a row or column edit of someone else leaves together.

import { type AxisChange, isSwap } from "./axis-resize.js";
import type { Range } from "./types/coordinates.js";

export interface RangePiece {
  readonly range: Range;
  /** Where the piece starts in the range as it was saved. */
  readonly rowOffset: number;
  readonly colOffset: number;
}

export function wholeRange(range: Range): RangePiece {
  return { range, rowOffset: 0, colOffset: 0 };
}

export function cellCount({ start, end }: Range): number {
  return (end.row - start.row + 1) * (end.col - start.col + 1);
}

/** An insert splits a piece around the new lines, a delete cuts its lines out, and a move takes its lines elsewhere. */
export function piecesAfterChange(piece: RangePiece, edit: AxisChange): RangePiece[] {
  const { range } = piece;
  if (range.sheet !== edit.sheet) return [piece];
  const { axis, at } = edit;
  const start = range.start[axis];
  const end = range.end[axis] + 1;

  if (isSwap(edit)) {
    const middle = at + edit.first;
    const last = middle + edit.second;
    const between = (from: number, to: number, shift: number) =>
      part(piece, axis, Math.max(start, from), Math.min(end, to), shift);

    return [
      between(start, at, 0),
      between(at, middle, edit.second),
      between(middle, last, -edit.first),
      between(last, end, 0),
    ].filter((kept) => kept !== null);
  }

  const { delta } = edit;
  const before = part(piece, axis, start, Math.min(end, at), 0);
  const after = part(piece, axis, Math.max(start, delta < 0 ? at - delta : at), end, delta);
  return [before, after].filter((kept) => kept !== null);
}

function part(
  piece: RangePiece,
  axis: AxisChange["axis"],
  start: number,
  end: number,
  shift: number,
): RangePiece | null {
  if (start >= end) return null;
  const { range } = piece;
  const skipped = start - range.start[axis];
  return {
    range: {
      sheet: range.sheet,
      start: { ...range.start, [axis]: start + shift },
      end: { ...range.end, [axis]: end - 1 + shift },
    },
    rowOffset: piece.rowOffset + (axis === "row" ? skipped : 0),
    colOffset: piece.colOffset + (axis === "col" ? skipped : 0),
  };
}
