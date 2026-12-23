// Undo and redo leave the cells alone that someone else wrote since (`others-cells.ts`), as they do
// with notes and names (`history-items.ts`). A step that can't leave a single cell out, because it
// deletes its row or puts another cell there, waits until the cell is empty.

import { cellA1 } from "./a1.js";
import type { HistoryAction, HistoryPart } from "./history.js";
import { movedBlock } from "./operation-facts.js";
import {
  areasAfter,
  intersection,
  movesAreas,
  piecesWithout,
  rangesWithout,
  writtenCells,
} from "./others-cells.js";
import { cellCount, operationPieces, type RangePiece, wholeRange } from "./range-pieces.js";
import { decodeRestoreBlock } from "./restore-block.js";
import { cellRange, normalizedRange, rangesIntersect, SHEET_LAST } from "./store/ranges.js";
import type { CellAddress, Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { Store } from "./types/store.js";

/** The cells of `areas` that `operation` can't spare: it deletes them, or puts other cells there. */
function not_spared(areas: readonly Range[], operation: DocumentOp): Range[] {
  const within = (range: Range) =>
    areas.map((area) => intersection(area, range)).filter((area) => area !== null);

  // The sheet itself refuses to take away last rows or columns that hold something.
  if ("atEnd" in operation && operation.atEnd) return [];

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
      return within(movedBlock(operation)).flatMap((area) => rangesWithout(area, [from]));
    }
    default:
      return [];
  }
}

export interface SparedAction {
  readonly action: HistoryAction;
  /** How many cells the action left alone. */
  readonly spared: number;
  /** A cell with someone else's contents that the action can't leave alone, such as `Data!B5`. */
  readonly blockedBy: string | null;
}

/**
 * `action` without the cells of `areas`, where others wrote since. The action's operations apply one
 * after the other, so the areas follow each of them.
 */
export function spareOthersCells(
  store: Store,
  action: HistoryAction,
  written: readonly Range[],
): SparedAction {
  let areas = written;
  /** The operations before the current one that moved cells. */
  const earlier: DocumentOp[] = [];
  let spared = 0;
  const parts: HistoryPart[] = [];

  const spare = (pieces: readonly RangePiece[]): RangePiece[] => {
    const left = pieces.flatMap((piece) => piecesWithout(piece, areas));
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
      if (not_spared(areas, operation).length > 0) {
        const cell = blocking_cell(store, written, earlier, operation);
        if (cell) return { action, spared: 0, blockedBy: cell };
      }

      const range = operation.op === "moveCells" ? null : writtenCells(operation);
      if (range && areas.some((area) => rangesIntersect(area, range))) {
        patches.push(...spared_operation(operation, spare));
      } else {
        patches.push(operation);
      }
      if (movesAreas(operation)) {
        areas = areasAfter(areas, operation);
        earlier.push(operation);
      }
    }
    if (patches.length > 0) parts.push({ kind: "patches", patches });
  }

  return { action: parts, spared, blockedBy: null };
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

/**
 * The first cell in reading order that others wrote and that `operation` can't
 * spare: the same refusal names the same cell, however the areas are split. The
 * sheet still shows it where it is before the `earlier` operations of the step.
 */
function blocking_cell(
  store: Store,
  written: readonly Range[],
  earlier: readonly DocumentOp[],
  operation: DocumentOp,
): string | null {
  let first: FilledCell | null = null;

  for (const range of written) {
    // The areas of one sheet follow each other.
    if (first && first.sheet !== range.sheet) break;

    for (const cell of filled_cells(store, range)) {
      if (first && !is_before(cell, first)) break;

      const then = earlier.reduce<readonly Range[]>(areasAfter, [cellRange(cell)]);
      if (not_spared(then, operation).length > 0) first = cell;
    }
  }

  return first && `${first.name}!${cellA1(first.row, first.col)}`;
}

interface FilledCell extends CellAddress {
  /** Of the sheet. */
  readonly name: string;
}

const is_before = (a: CellAddress, b: CellAddress) =>
  a.row < b.row || (a.row === b.row && a.col < b.col);

function* filled_cells(store: Store, { sheet, start, end }: Range): Generator<FilledCell> {
  const meta = store.getWorkbook().sheets.find(({ id }) => id === sheet);
  if (!meta) return;

  const last_row = Math.min(end.row, meta.rowCount - 1);
  const last_col = Math.min(end.col, meta.columns.length - 1);

  for (let row = start.row; row <= last_row; row++) {
    for (let col = start.col; col <= last_col; col++) {
      const addr = { sheet, row, col };
      if (store.getCell(addr).resolved !== null || store.getFormula(addr) !== null) {
        yield { ...addr, name: meta.name };
      }
    }
  }
}
