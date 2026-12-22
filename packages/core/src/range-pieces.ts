// The parts of a saved range that an edit of someone else leaves of it.

import { type AxisChange, isSwap } from "./axis-resize.js";
import { sliceBlock } from "./block-values.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp, SnapshotCell } from "./types/document.js";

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

/** What is left of a piece without the cells of `taken`. */
export function piecesWithout(piece: RangePiece, taken: Range): RangePiece[] {
  const { sheet, start, end } = piece.range;
  const top = Math.max(start.row, taken.start.row);
  const bottom = Math.min(end.row, taken.end.row);
  const left = Math.max(start.col, taken.start.col);
  const right = Math.min(end.col, taken.end.col);
  if (sheet !== taken.sheet || top > bottom || left > right) return [piece];

  const cut = (r0: number, c0: number, r1: number, c1: number): RangePiece => ({
    range: { sheet, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } },
    rowOffset: piece.rowOffset + r0 - start.row,
    colOffset: piece.colOffset + c0 - start.col,
  });

  return [
    cut(start.row, start.col, top - 1, end.col),
    cut(top, start.col, bottom, left - 1),
    cut(top, right + 1, bottom, end.col),
    cut(bottom + 1, start.col, end.row, end.col),
  ].filter(({ range }) => range.start.row <= range.end.row && range.start.col <= range.end.col);
}

/** An operation that writes a range of cells. */
export type RangeOperation = Extract<
  DocumentOp,
  { op: "setRange" | "setBlock" | "setRangeStyle" | "clearRange" }
>;

/** `operation` for the pieces that are left of its range. */
export function operationPieces(
  operation: RangeOperation,
  pieces: readonly RangePiece[],
): DocumentOp[] {
  return pieces.flatMap((piece): DocumentOp[] => {
    const { range } = piece;
    switch (operation.op) {
      case "setRange": {
        const cells = cells_in(operation.cells, piece);
        return cells.length > 0 ? [{ ...operation, range, cells }] : [];
      }
      case "setBlock":
        return [blockPiece(operation, piece)];
      case "setRangeStyle":
      case "clearRange":
        return [{ ...operation, range }];
    }
  });
}

export function blockPiece(
  operation: Extract<DocumentOp, { op: "setBlock" }>,
  { range, rowOffset, colOffset }: RangePiece,
): DocumentOp {
  const rows = range.end.row - range.start.row + 1;
  return { ...sliceBlock(operation, rowOffset, rows, colOffset, columnCount(range)), range };
}

function cells_in(cells: readonly SnapshotCell[], piece: RangePiece): SnapshotCell[] {
  const rows = piece.range.end.row - piece.range.start.row + 1;
  const cols = columnCount(piece.range);

  return cells.flatMap((cell) => {
    const row = cell.rowOffset - piece.rowOffset;
    const col = cell.colOffset - piece.colOffset;
    if (row < 0 || row >= rows || col < 0 || col >= cols) return [];
    return [{ ...cell, rowOffset: row, colOffset: col }];
  });
}

export function columnCount({ start, end }: Range): number {
  return end.col - start.col + 1;
}
