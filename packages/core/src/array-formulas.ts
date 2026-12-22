import { EXCEL_COLUMNS, EXCEL_ROWS } from "./defined-name.js";
import { packedCellValue, packedSources } from "./packed-cell.js";
import type { ArraySize, CellValue } from "./types/cell.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/** Excel's message when an edit would change some cells of an array and leave others. */
export const REFUSED_PART_OF_ARRAY = "You can't change part of an array.";

/** Why a write of an array formula without the rest of its area is refused. */
export const REFUSED_ARRAY_WITHOUT_AREA =
  "An array formula must be written together with all the cells of its area, and these must be empty.";

const LAST_ROW = EXCEL_ROWS - 1;
const LAST_COLUMN = EXCEL_COLUMNS - 1;

/** Four corners per area, as the engine lists them: first row, first column, last row, last column. */
const CORNERS = 4;

/** The array formulas of one sheet that were entered with Ctrl+Shift+Enter. */
export class SheetArrays {
  constructor(private readonly corners: Uint32Array) {}

  /** The area of the array formula in a cell; undefined for any other cell. */
  sizeAt(row: number, col: number): ArraySize | undefined {
    const { corners } = this;
    for (let index = 0; index < corners.length; index += CORNERS) {
      if (corners[index] !== row || corners[index + 1] !== col) continue;

      return {
        rows: corners[index + 2]! - row + 1,
        cols: corners[index + 3]! - col + 1,
      };
    }

    return undefined;
  }

  /** Whether an array of several cells reaches into the area with these corners. */
  reachesInto([top, left, bottom, right]: readonly number[]): boolean {
    const { corners } = this;
    for (let index = 0; index < corners.length; index += CORNERS) {
      const first_row = corners[index]!;
      const first_col = corners[index + 1]!;
      const last_row = corners[index + 2]!;
      const last_col = corners[index + 3]!;
      if (first_row === last_row && first_col === last_col) continue;

      const apart =
        first_row > bottom! || last_row < top! || first_col > right! || last_col < left!;
      if (!apart) return true;
    }

    return false;
  }
}

export function isArraySize(value: unknown): value is ArraySize {
  if (typeof value !== "object" || value === null) return false;
  const { rows, cols } = value as Partial<Record<keyof ArraySize, unknown>>;
  return [rows, cols].every((size) => Number.isSafeInteger(size) && Number(size) >= 1);
}

/** Whether `patch` writes an array formula. */
export function writesArray(patch: DocumentOp): boolean {
  const is_array = (value: CellValue): boolean =>
    value.kind === "formula" && value.array !== undefined;

  switch (patch.op) {
    case "set":
      return is_array(patch.value);
    case "setRange":
      return patch.cells.some((cell) => is_array(cell.value));
    case "setBlock":
      return patch.block.formulas?.some(([, , array]) => array !== undefined) ?? false;
    default:
      return false;
  }
}

/** Cells that change together, so each array formula has to lie wholly inside or outside them. */
export interface ArrayEdit {
  readonly sheet: SheetId;
  /** First row, first column, last row and last column of each area, as the engine takes them. */
  readonly corners: readonly number[];
  /** Whether an array of several cells may not even lie wholly inside: a sort, or a table. */
  readonly refusesWhole?: true;
}

/**
 * What `operations` change, for the check that no array is changed in part. They are one operation,
 * or consecutive `set`s on one sheet, which can write an array whole that each alone would cut.
 */
export function arrayEdits(operations: readonly DocumentOp[]): ArrayEdit[] {
  const [first] = operations;
  if (!first) return [];

  if (first.op === "set") {
    const corners = operations.flatMap((patch) =>
      patch.op === "set" ? corners_of({ start: patch.addr, end: patch.addr }) : [],
    );
    return [{ sheet: first.addr.sheet, corners }];
  }

  return edits_of(first);
}

function edits_of(patch: DocumentOp): ArrayEdit[] {
  switch (patch.op) {
    case "setRange": {
      const { sheet, start, end } = patch.range;
      const top = Math.min(start.row, end.row);
      const left = Math.min(start.col, end.col);
      const corners = patch.cells.flatMap(({ rowOffset, colOffset }) => {
        const cell = { row: top + rowOffset, col: left + colOffset };
        return corners_of({ start: cell, end: cell });
      });
      return [{ sheet, corners }];
    }

    case "setBlock":
    case "restoreBlock":
      return [{ sheet: patch.range.sheet, corners: corners_of(patch.range) }];

    case "clearRange":
      return (patch.contents ?? true)
        ? [{ sheet: patch.range.sheet, corners: corners_of(patch.range) }]
        : [];

    case "permuteRows":
      return [{ sheet: patch.range.sheet, corners: corners_of(patch.range), refusesWhole: true }];

    case "addMerge":
      return [{ sheet: patch.sheet, corners: corners_of(patch.merge) }];

    case "addTable":
      return [table_edit(patch.table.range)];
    case "updateTable":
      return patch.patch.range ? [table_edit(patch.patch.range)] : [];

    case "addRows":
      return [{ sheet: patch.sheet, corners: rows_of(patch.at) }];
    case "removeRows":
      return [{ sheet: patch.sheet, corners: rows_of(patch.at, patch.count) }];
    case "moveRows":
      return [
        { sheet: patch.sheet, corners: rows_of(patch.from, patch.count) },
        { sheet: patch.sheet, corners: rows_of(landing_line(patch)) },
      ];

    case "addColumns":
      return [{ sheet: patch.sheet, corners: columns_of(patch.at) }];
    case "removeColumns":
      return [{ sheet: patch.sheet, corners: columns_of(patch.at, patch.count) }];
    case "moveColumns":
      return [
        { sheet: patch.sheet, corners: columns_of(patch.from, patch.count) },
        { sheet: patch.sheet, corners: columns_of(landing_line(patch)) },
      ];

    case "moveCells":
      return moved_edits(patch);

    default:
      return [];
  }
}

function table_edit(range: Range): ArrayEdit {
  return { sheet: range.sheet, corners: corners_of(range), refusesWhole: true };
}

/** The cells that move, and those they land on; an array that moves whole may land on itself. */
function moved_edits({ range, to, shift }: Extract<DocumentOp, { op: "moveCells" }>): ArrayEdit[] {
  const [top, left, bottom, right] = corners_of(range);
  const from = [top, left, bottom, right];
  const target = [to.row, to.col, to.row + bottom - top, to.col + right - left];
  const moved: ArrayEdit = { sheet: range.sheet, corners: from };

  if (to.sheet !== range.sheet) return [moved, { sheet: to.sheet, corners: target }];

  // Inserting or deleting cells also changes those between the two places.
  const changed = shift
    ? [
        Math.min(top, target[0]!),
        Math.min(left, target[1]!),
        Math.max(bottom, target[2]!),
        Math.max(right, target[3]!),
      ]
    : [...from, ...target];
  return [moved, { sheet: range.sheet, corners: changed }];
}

/** Where moved lines are inserted, counted before they are taken out. */
function landing_line({ from, count, to }: { from: number; count: number; to: number }): number {
  return to > from ? to + count : to;
}

type Corners = [top: number, left: number, bottom: number, right: number];

function corners_of({ start, end }: Pick<Range, "start" | "end">): Corners {
  return [
    Math.min(start.row, end.row),
    Math.min(start.col, end.col),
    Math.max(start.row, end.row),
    Math.max(start.col, end.col),
  ];
}

/**
 * `count` whole rows from `first` on. Without a count, all rows below: an insertion at `first` cuts
 * an array exactly when only a part of it lies there.
 */
function rows_of(first: number, count = EXCEL_ROWS - first): Corners {
  return [first, 0, first + count - 1, LAST_COLUMN];
}

/** `count` whole columns from `first` on; without a count, all columns to the right. */
function columns_of(first: number, count = EXCEL_COLUMNS - first): Corners {
  return [0, first, LAST_ROW, first + count - 1];
}

/**
 * Whether every array formula that `operations` write comes with all the cells of its area, the
 * others empty. Undo then puts back the whole area, not only the cell with the formula.
 */
export function writesArraysWhole(operations: readonly DocumentOp[]): boolean {
  if (!operations.some(writesArray)) return true;

  const cells = new Map<string, CellValue>();
  const write = (row: number, col: number, value: CellValue): void => {
    cells.set(`${row}:${col}`, value);
  };

  for (const patch of operations) {
    if (patch.op === "set") write(patch.addr.row, patch.addr.col, patch.value);
    if (patch.op === "setRange") {
      for (const cell of patch.cells) write(cell.rowOffset, cell.colOffset, cell.value);
    }
    if (patch.op === "setBlock") {
      const sources = packedSources(patch.block);
      patch.block.values.forEach((_, offset) => {
        const row = Math.floor(offset / patch.block.colCount);
        write(row, offset % patch.block.colCount, packedCellValue(patch.block, sources, offset));
      });
    }
  }

  for (const [key, value] of cells) {
    if (value.kind !== "formula" || !value.array) continue;
    const [row, col] = key.split(":").map(Number) as [number, number];
    const { rows, cols } = value.array;

    // An area of more cells than were written can't be whole; don't walk it.
    if (rows * cols > cells.size) return false;
    for (let offset = 1; offset < rows * cols; offset++) {
      const covered = cells.get(`${row + Math.floor(offset / cols)}:${col + (offset % cols)}`);
      if (covered?.kind !== "literal" || covered.value !== null) return false;
    }
  }

  return true;
}
