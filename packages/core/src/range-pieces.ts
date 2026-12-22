// The parts of a saved range that a row or column insert or delete of someone else leaves together.

import { type AxisResize } from "./axis-resize.js";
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

/** An insert splits a piece around the new lines; a delete cuts its lines out. */
export function piecesAfterResize(piece: RangePiece, edit: AxisResize): RangePiece[] {
  const { range } = piece;
  if (range.sheet !== edit.sheet) return [piece];
  const { axis, at, delta } = edit;
  const start = range.start[axis];
  const end = range.end[axis] + 1;
  const before = part(piece, axis, start, Math.min(end, at), 0);
  const after = part(piece, axis, Math.max(start, delta < 0 ? at - delta : at), end, delta);
  return [before, after].filter((kept) => kept !== null);
}

function part(
  piece: RangePiece,
  axis: AxisResize["axis"],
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
