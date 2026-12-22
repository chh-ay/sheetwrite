// The cells that someone else wrote since a step of the user, and where they are on the sheet that the
// step applies to. `spared-cells.ts` leaves them out of undo and redo.

import { type AxisChange, type AxisSwap, axisChange } from "./axis-resize.js";
import { getEngine } from "./engine.js";
import { movedBlock } from "./operation-facts.js";
import { piecesAfterChange, type RangePiece, wholeRange } from "./range-pieces.js";
import { decodeRowOrder, type PermuteRowsOperation } from "./row-order.js";
import { cellRange, normalizedRange, rangesIntersect, SHEET_LAST } from "./store/ranges.js";
import type { Range, SheetId } from "./types/coordinates.js";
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
    // Every row of a sorted range may hold another row's cells.
    case "permuteRows":
      return normalizedRange(operation.range);
    case "moveCells":
      return movedBlock(operation);
    default:
      return null;
  }
}

export function intersection(left: Range, right: Range): Range | null {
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

/** What is left of a piece outside `holes`. */
export function piecesWithout(piece: RangePiece, holes: readonly Range[]): RangePiece[] {
  const met = holes.filter((hole) => rangesIntersect(piece.range, hole));
  if (met.length === 0) return [piece];

  // The engine inserts each hole in its place, which is fast from top to bottom only.
  met.sort((left, right) => left.start.row - right.start.row);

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

export function rangesWithout(range: Range, holes: readonly Range[]): Range[] {
  return piecesWithout(wholeRange(range), holes).map((piece) => piece.range);
}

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
      ...rangesWithout(area, [lane]),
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
  return [...rangesWithout(area, [from, to]), ...(moved ? [moved] : [])];
}

const landings = new WeakMap<PermuteRowsOperation, Uint32Array>();

/** For each row of a sorted range, the row where the sort put it. */
function landing_rows(operation: PermuteRowsOperation): Uint32Array | null {
  const known = landings.get(operation);
  if (known) return known;
  const order = decodeRowOrder(operation);
  if (!order) return null;

  const landing = new Uint32Array(order.length);
  for (const [to, from] of order.entries()) landing[from] = to;
  landings.set(operation, landing);
  return landing;
}

function after_sort(area: Range, operation: PermuteRowsOperation): Range[] {
  const sorted = normalizedRange(operation.range);
  const inside = intersection(area, sorted);
  const landing = inside && landing_rows(operation);
  if (!landing) return [area];

  const top = sorted.start.row;
  const rows = landing.slice(inside.start.row - top, inside.end.row - top + 1).sort();
  const parts = rangesWithout(area, [sorted]);

  let first = 0;
  for (let index = 1; index <= rows.length; index++) {
    // Rows that lie together stay one range.
    if (index < rows.length && rows[index] === rows[index - 1]! + 1) continue;
    const start = { row: top + rows[first]!, col: inside.start.col };
    parts.push({ ...inside, start, end: { row: top + rows[index - 1]!, col: inside.end.col } });
    first = index;
  }

  return parts;
}

/** Whether `operation` changes where cells are, so that {@link areasAfter} has to follow it. */
export function movesAreas(operation: DocumentOp): boolean {
  return (
    line_change(operation) !== null ||
    operation.op === "moveCells" ||
    operation.op === "permuteRows"
  );
}

/** Rows or columns added at the sheet's end move no cell, and only empty ones are taken away there. */
function line_change(operation: DocumentOp): AxisChange | null {
  return "atEnd" in operation && operation.atEnd ? null : axisChange(operation);
}

/** Where `areas` are after `operation`, without the cells that it deletes or replaces with others. */
export function areasAfter(areas: readonly Range[], operation: DocumentOp): readonly Range[] {
  const change = line_change(operation);
  if (change) {
    return areas.flatMap((area) =>
      piecesAfterChange(wholeRange(area), change).map(({ range }) => range),
    );
  }

  if (operation.op === "moveCells") return areas.flatMap((area) => after_cut(area, operation));
  if (operation.op === "permuteRows") return areas.flatMap((area) => after_sort(area, operation));
  return areas;
}

/** What a list of operations can do to cells that others wrote. */
export interface CellReach {
  /** The operations that change where cells are; {@link areasAfter} follows them. */
  readonly moving: readonly DocumentOp[];
  /** For each sheet, the rectangle around the cells that the list writes; null when it moves cells. */
  readonly written: ReadonlyMap<SheetId, Range> | null;
}

const reaches = new WeakMap<readonly DocumentOp[], CellReach>();

/** Kept for each list, because every edit of someone else asks for all of them again. */
export function reachOf(operations: readonly DocumentOp[]): CellReach {
  let reach = reaches.get(operations);
  if (reach) return reach;

  const moving = operations.filter(movesAreas);
  const written = new Map<SheetId, Range>();
  for (const operation of operations) {
    const range =
      operation.op === "removeSheet" ? sheet_range(operation.sheet) : writtenCells(operation);
    if (range) written.set(range.sheet, around(written.get(range.sheet) ?? range, range));
  }

  reach = { moving, written: moving.length > 0 ? null : written };
  reaches.set(operations, reach);
  return reach;
}

const sheet_range = (sheet: SheetId): Range => ({
  sheet,
  start: { row: 0, col: 0 },
  end: { ...SHEET_LAST },
});

function around(left: Range, right: Range): Range {
  return {
    sheet: left.sheet,
    start: {
      row: Math.min(left.start.row, right.start.row),
      col: Math.min(left.start.col, right.start.col),
    },
    end: {
      row: Math.max(left.end.row, right.end.row),
      col: Math.max(left.end.col, right.end.col),
    },
  };
}

/** Areas of cells, each once: someone may write the same cells for hours. */
export class CellAreas {
  private readonly areas = new Map<string, Range>();

  constructor(areas: Iterable<Range> = []) {
    for (const area of areas) this.add(area);
  }

  add(area: Range): void {
    const { sheet, start, end } = area;
    this.areas.set(`${start.row},${start.col},${end.row},${end.col},${sheet}`, area);
  }

  list(): Range[] {
    return [...this.areas.values()];
  }
}
