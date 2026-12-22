// The cells that someone else wrote since a step of the user. Undo and redo leave them alone, as they
// do with notes and names (`history-items.ts`). A step that can't leave a single cell out, because it
// deletes its row or puts another cell there, waits until the cell is empty.

import { type AxisSwap, axisChange } from "./axis-resize.js";
import { getEngine } from "./engine.js";
import type { HistoryAction, HistoryPart } from "./history.js";
import { movedBlock } from "./operation-facts.js";
import {
  cellCount,
  operationPieces,
  piecesAfterChange,
  type RangePiece,
  wholeRange,
} from "./range-pieces.js";
import { decodeRestoreBlock } from "./restore-block.js";
import { decodeRowOrder, type PermuteRowsOperation } from "./row-order.js";
import { cellRange, normalizedRange, rangesIntersect, SHEET_LAST } from "./store/ranges.js";
import type { CellAddress, Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

type MoveCellsOperation = Extract<DocumentOp, { op: "moveCells" }>;

/** The cells that `operation` gives other contents; a new style leaves the contents. */
export function writtenCells(operation: DocumentOp): Range | null {
  switch (operation.op) {
    case "set":
      return cellRange(operation.addr);
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "clearRange":
      return normalizedRange(operation.range);
    case "moveCells":
      return movedBlock(operation);
    default:
      return null;
  }
}

function intersection(left: Range, right: Range): Range | null {
  if (!rangesIntersect(left, right)) return null;

  return {
    sheet: left.sheet,
    start: {
      row: Math.max(left.start.row, right.start.row),
      col: Math.max(left.start.col, right.start.col),
    },
    end: {
      row: Math.min(left.end.row, right.end.row),
      col: Math.min(left.end.col, right.end.col),
    },
  };
}

function pieces_without(piece: RangePiece, holes: readonly Range[]): RangePiece[] {
  const met = holes.filter((hole) => rangesIntersect(piece.range, hole));
  if (met.length === 0) return [piece];

  const corners = ({ start, end }: Range) => [start.row, start.col, end.row, end.col];
  const left = getEngine().rangeWithout(
    Uint32Array.from(corners(piece.range)),
    Uint32Array.from(met.flatMap(corners)),
  );

  const { sheet, start } = piece.range;
  return Array.from({ length: left.length / 4 }, (_, index) => {
    const [top, first, bottom, last] = left.subarray(index * 4) as unknown as [
      number,
      number,
      number,
      number,
    ];
    return {
      range: { sheet, start: { row: top, col: first }, end: { row: bottom, col: last } },
      rowOffset: piece.rowOffset + top - start.row,
      colOffset: piece.colOffset + first - start.col,
    };
  });
}

const ranges_without = (range: Range, holes: readonly Range[]): Range[] =>
  pieces_without(wholeRange(range), holes).map((piece) => piece.range);

function after_cut(area: Range, operation: MoveCellsOperation): Range[] {
  const from = normalizedRange(operation.range);
  const to = movedBlock(operation);

  if (operation.shift) {
    // Excel's Insert and Delete of cells: two blocks of the same rows or columns change places.
    const axis = from.start.col === to.start.col ? "row" : "col";
    const [start, landing] = [from.start[axis], to.start[axis]];
    const count = from.end[axis] - start + 1;
    const between = Math.abs(landing - start);
    const swap: AxisSwap = {
      sheet: from.sheet,
      axis,
      at: Math.min(start, landing),
      first: start < landing ? count : between,
      second: start < landing ? between : count,
      moved: start < landing ? "first" : "second",
    };
    const lane = {
      ...from,
      start: { ...from.start, [axis]: 0 },
      end: { ...from.end, [axis]: SHEET_LAST[axis] },
    };
    const inside = intersection(area, lane);
    return [
      ...ranges_without(area, [lane]),
      ...(inside ? piecesAfterChange(wholeRange(inside), swap).map(({ range }) => range) : []),
    ];
  }

  const taken = intersection(area, from);
  const rows = to.start.row - from.start.row;
  const cols = to.start.col - from.start.col;
  const moved = taken && {
    sheet: to.sheet,
    start: { row: taken.start.row + rows, col: taken.start.col + cols },
    end: { row: taken.end.row + rows, col: taken.end.col + cols },
  };
  return [...ranges_without(area, [from, to]), ...(moved ? [moved] : [])];
}

function after_sort(area: Range, operation: PermuteRowsOperation): Range[] {
  const sorted = normalizedRange(operation.range);
  const inside = intersection(area, sorted);
  const order = inside && decodeRowOrder(operation);
  if (!order) return [area];

  const rows = Array.from(order).flatMap((from, to) => {
    const row = sorted.start.row + from;
    if (row < inside.start.row || row > inside.end.row) return [];
    const at = sorted.start.row + to;
    return [{ ...inside, start: { ...inside.start, row: at }, end: { ...inside.end, row: at } }];
  });
  return [...ranges_without(area, [sorted]), ...rows];
}

/** Whether `operation` changes where cells are, so that {@link areasAfter} has to follow it. */
export function movesAreas(operation: DocumentOp): boolean {
  return (
    axisChange(operation) !== null || operation.op === "moveCells" || operation.op === "permuteRows"
  );
}

/** Where `areas` are after `operation`, without the cells that it deletes or replaces with others. */
export function areasAfter(areas: readonly Range[], operation: DocumentOp): readonly Range[] {
  const change = axisChange(operation);
  if (change) {
    return areas.flatMap((area) =>
      piecesAfterChange(wholeRange(area), change).map(({ range }) => range),
    );
  }

  if (operation.op === "moveCells") return areas.flatMap((area) => after_cut(area, operation));
  if (operation.op === "permuteRows") return areas.flatMap((area) => after_sort(area, operation));
  return areas;
}

/** `areas` with one more, joined to the last one where the two make a rectangle: someone types down a column. */
export function withArea(areas: readonly Range[], added: Range): readonly Range[] {
  const last = areas.at(-1);
  if (!last || last.sheet !== added.sheet) return [...areas, added];
  if (ranges_without(added, [last]).length === 0) return areas;

  const same_columns = last.start.col === added.start.col && last.end.col === added.end.col;
  const same_rows = last.start.row === added.start.row && last.end.row === added.end.row;
  if (same_columns && last.end.row + 1 === added.start.row) {
    return [...areas.slice(0, -1), { ...last, end: added.end }];
  }
  if (same_rows && last.end.col + 1 === added.start.col) {
    return [...areas.slice(0, -1), { ...last, end: added.end }];
  }
  return [...areas, added];
}

/** The cells of `areas` that `operation` can't spare: it deletes them, or puts other cells there. */
function not_spared(areas: readonly Range[], operation: DocumentOp): Range[] {
  const within = (range: Range) =>
    areas.map((area) => intersection(area, range)).filter((area) => area !== null);

  switch (operation.op) {
    case "removeRows": {
      const { sheet, at, count } = operation;
      const end = { row: at + count - 1, col: SHEET_LAST.col };
      return within({ sheet, start: { row: at, col: 0 }, end });
    }
    case "removeColumns": {
      const { sheet, at, count } = operation;
      const end = { row: SHEET_LAST.row, col: at + count - 1 };
      return within({ sheet, start: { row: 0, col: at }, end });
    }
    case "removeSheet":
      return areas.filter(({ sheet }) => sheet === operation.sheet);
    case "moveCells": {
      if (operation.shift) return [];
      const from = normalizedRange(operation.range);
      return within(movedBlock(operation)).flatMap((area) => ranges_without(area, [from]));
    }
    default:
      return [];
  }
}

export interface SparedAction {
  readonly action: HistoryAction;
  /** How many cells the action left alone. */
  readonly spared: number;
  /** A cell that holds someone else's contents and that the action can't leave alone. */
  readonly inTheWay: CellAddress | null;
}

/**
 * `action` without the cells of `areas`, where others wrote since. The action's operations apply one
 * after the other, so the areas follow each of them. `first_filled` finds a cell with contents.
 */
export function spareOthersCells(
  action: HistoryAction,
  written: readonly Range[],
  first_filled: (range: Range) => CellAddress | null,
): SparedAction {
  let areas = written;
  let spared = 0;
  const parts: HistoryPart[] = [];

  const spare = (pieces: readonly RangePiece[]): RangePiece[] => {
    const left = pieces.flatMap((piece) => pieces_without(piece, areas));
    const size = (list: readonly RangePiece[]) =>
      list.reduce((sum, { range }) => sum + cellCount(range), 0);
    spared += size(pieces) - size(left);
    return left;
  };

  for (const part of action) {
    if (part.kind === "rangeSnapshot") {
      const pieces = spare(part.pieces ?? [wholeRange(part.range)]);
      if (pieces.length > 0) parts.push({ ...part, pieces });
      continue;
    }

    const patches: DocumentOp[] = [];
    for (const operation of part.patches) {
      for (const range of not_spared(areas, operation)) {
        const in_the_way = first_filled(range);
        if (in_the_way) return { action, spared: 0, inTheWay: in_the_way };
      }

      const range = operation.op === "moveCells" ? null : writtenCells(operation);
      if (range && areas.some((area) => rangesIntersect(area, range))) {
        patches.push(...spared_operation(operation, spare));
      } else {
        patches.push(operation);
      }
      if (movesAreas(operation)) areas = areasAfter(areas, operation);
    }
    if (patches.length > 0) parts.push({ kind: "patches", patches });
  }

  return { action: parts, spared, inTheWay: null };
}

function spared_operation(
  operation: DocumentOp,
  spare: (pieces: readonly RangePiece[]) => RangePiece[],
): DocumentOp[] {
  switch (operation.op) {
    case "set":
      return spare([wholeRange(cellRange(operation.addr))]).length > 0 ? [operation] : [];
    case "setRange":
    case "setBlock":
    case "clearRange":
      return operationPieces(operation, spare([wholeRange(operation.range)]));
    case "restoreBlock": {
      const { range } = operation;
      const block = decodeRestoreBlock(operation);
      return operationPieces({ op: "setBlock", range, block }, spare([wholeRange(range)]));
    }
    default:
      return [operation];
  }
}
