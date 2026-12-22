import { shiftA1Refs } from "./a1.js";
import { EXCEL_COLUMNS, EXCEL_ROWS } from "./defined-name.js";
import { formulaValue, packedCellValue, packedSources } from "./packed-cell.js";
import type { ArraySize, CellValue } from "./types/cell.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/** Excel's message when an edit would change some cells of an array and leave others. */
export const REFUSED_PART_OF_ARRAY = "You can't change part of an array.";

/** Excel's message when an array of several cells and a table would overlap. */
export const REFUSED_IN_TABLE = "Multi-cell array formulas aren't allowed in tables.";

/** Why a write of an array formula without the rest of its area is refused. */
export const REFUSED_ARRAY_WITHOUT_AREA =
  "An array formula must be written together with all the cells of its area, and these must be empty.";

const LAST_ROW = EXCEL_ROWS - 1;
const LAST_COLUMN = EXCEL_COLUMNS - 1;

/** Four corners per area, as the engine lists them: first row, first column, last row, last column. */
const CORNERS = 4;

/** First row, first column, last row and last column of an area. */
export type Corners = readonly [top: number, left: number, bottom: number, right: number];

/** The four numbers from `index` on of a list that the engine gave. */
export function asCorners(list: Uint32Array, index = 0): Corners {
  return [list[index]!, list[index + 1]!, list[index + 2]!, list[index + 3]!];
}

export function overlaps(one: Corners, other: Corners): boolean {
  return one[0] <= other[2] && other[0] <= one[2] && one[1] <= other[3] && other[1] <= one[3];
}

export function holdsSeveral([top, left, bottom, right]: Corners): boolean {
  return top !== bottom || left !== right;
}

/** The array formulas of one sheet that were entered with Ctrl+Shift+Enter. */
export class SheetArrays {
  /** Where each array's corners start in `corners`, by its first cell. */
  private readonly starts = new Map<number, number>();

  constructor(private readonly corners: Uint32Array) {
    for (let index = 0; index < corners.length; index += CORNERS) {
      this.starts.set(position(corners[index]!, corners[index + 1]!), index);
    }
  }

  get isEmpty(): boolean {
    return this.corners.length === 0;
  }

  /** The area of the array formula in a cell; undefined for any other cell. */
  sizeAt(row: number, col: number): ArraySize | undefined {
    if (this.isEmpty) return undefined;

    const index = this.starts.get(position(row, col));
    return index === undefined ? undefined : size_of(asCorners(this.corners, index));
  }

  /** The areas of the arrays that reach into `area`. */
  *within(area: Corners): Generator<Corners> {
    for (let index = 0; index < this.corners.length; index += CORNERS) {
      const array = asCorners(this.corners, index);
      if (overlaps(array, area)) yield array;
    }
  }

  /** Whether an array of several cells reaches into `area`. */
  reachesInto(area: Corners): boolean {
    for (const array of this.within(area)) {
      if (holdsSeveral(array)) return true;
    }

    return false;
  }
}

export function isArraySize(value: unknown): value is ArraySize {
  if (typeof value !== "object" || value === null) return false;
  const { rows, cols } = value as Partial<Record<keyof ArraySize, unknown>>;
  return [rows, cols].every((size) => Number.isSafeInteger(size) && Number(size) >= 1);
}

function position(row: number, col: number): number {
  return row * EXCEL_COLUMNS + col;
}

function size_of([top, left, bottom, right]: Corners): ArraySize {
  return { rows: bottom - top + 1, cols: right - left + 1 };
}

/** One copied cell of an array formula, by its place among the copied rows and columns. */
export interface CopiedArrayCell {
  readonly row: number;
  readonly col: number;
  readonly value: CellValue;
}

/**
 * What copying gives for the cells of array formulas, as in Excel: an array that is copied whole
 * stays one, and any other copied cell becomes an array of its own, with the references moved by
 * its distance from the array's first cell. `rows` are the copied data rows from `cols.first` on;
 * `source` reads a formula.
 */
export function copiedArrays(
  arrays: SheetArrays,
  rows: readonly number[],
  cols: { readonly first: number; readonly last: number },
  source: (row: number, col: number) => string | null,
): CopiedArrayCell[] {
  const places = new Map(rows.map((row, index) => [row, index]));
  const [first_row, last_row] = bounds_of(rows);
  const area: Corners = [first_row, cols.first, last_row, cols.last];
  const copied: CopiedArrayCell[] = [];

  for (const array of arrays.within(area)) {
    const [top, left, bottom, right] = array;
    const src = source(top, left);
    if (src === null) continue;

    const size = size_of(array);
    const first = places.get(top);
    const whole =
      first !== undefined &&
      left >= cols.first &&
      right <= cols.last &&
      Array.from({ length: size.rows }, (_, offset) => rows[first + offset]).every(
        (row, offset) => row === top + offset,
      );

    if (whole) {
      copied.push({ row: first, col: left - cols.first, value: formulaValue(src, size) });
      continue;
    }

    for (let row = Math.max(top, first_row); row <= Math.min(bottom, last_row); row++) {
      const place = places.get(row);
      if (place === undefined) continue;

      for (let col = Math.max(left, cols.first); col <= Math.min(right, cols.last); col++) {
        copied.push({
          row: place,
          col: col - cols.first,
          value: formulaValue(shiftA1Refs(src, row - top, col - left), { rows: 1, cols: 1 }),
        });
      }
    }
  }

  return copied;
}

/** The lowest and the highest of `rows`. */
function bounds_of(rows: readonly number[]): [first: number, last: number] {
  let first = Number.POSITIVE_INFINITY;
  let last = Number.NEGATIVE_INFINITY;
  for (const row of rows) {
    first = Math.min(first, row);
    last = Math.max(last, row);
  }

  return [first, last];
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
  /** The area, where not even a whole array of several cells may lie in it: a sort, or a table. */
  readonly whole?: Corners;
  /** Excel's message, where it is not the usual one. */
  readonly message?: string;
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
      patch.op === "set" ? cornersOf({ start: patch.addr, end: patch.addr }) : [],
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
        return cornersOf({ start: cell, end: cell });
      });
      return [{ sheet, corners }];
    }

    case "setBlock":
    case "restoreBlock":
      return [{ sheet: patch.range.sheet, corners: cornersOf(patch.range) }];

    case "clearRange":
      return (patch.contents ?? true)
        ? [{ sheet: patch.range.sheet, corners: cornersOf(patch.range) }]
        : [];

    case "permuteRows":
      return [{ sheet: patch.range.sheet, corners: [], whole: cornersOf(patch.range) }];

    case "addMerge":
      return [
        {
          sheet: patch.sheet,
          corners: [patch.merge.r0, patch.merge.c0, patch.merge.r1, patch.merge.c1],
        },
      ];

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
  return { sheet: range.sheet, corners: [], whole: cornersOf(range), message: REFUSED_IN_TABLE };
}

/** The cells that move, and those they land on; an array that moves whole may land on itself. */
function moved_edits({ range, to, shift }: Extract<DocumentOp, { op: "moveCells" }>): ArrayEdit[] {
  const [top, left, bottom, right] = cornersOf(range);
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

export function cornersOf({ start, end }: Pick<Range, "start" | "end">): Corners {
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
 * The areas of the array formulas that `operations` write, or null when one comes without all the
 * cells of its area, the others empty. Undo then puts back the whole area, not only the cell with
 * the formula.
 */
export function writtenAreas(operations: readonly DocumentOp[]): Corners[] | null {
  if (!operations.some(writesArray)) return [];

  const cells = written_cells(operations);
  const areas: Corners[] = [];
  for (const [key, value] of cells) {
    if (value.kind !== "formula" || !value.array) continue;
    const [row, col] = key.split(":").map(Number) as [number, number];
    const { rows, cols } = value.array;

    // An area of more cells than were written can't be whole; don't walk it.
    if (rows * cols > cells.size) return null;
    for (let offset = 1; offset < rows * cols; offset++) {
      const covered = cells.get(cell_key(row + Math.floor(offset / cols), col + (offset % cols)));
      if (covered?.kind !== "literal" || covered.value !== null) return null;
    }

    areas.push([row, col, row + rows - 1, col + cols - 1]);
  }

  return areas;
}

/** The value of every cell that `operations` write, by its row and column. */
function written_cells(operations: readonly DocumentOp[]): Map<string, CellValue> {
  const cells = new Map<string, CellValue>();

  for (const patch of operations) {
    if (patch.op === "set") {
      cells.set(cell_key(patch.addr.row, patch.addr.col), patch.value);
    } else if (patch.op === "setRange") {
      const [top, left] = cornersOf(patch.range);
      for (const { rowOffset, colOffset, value } of patch.cells) {
        cells.set(cell_key(top + rowOffset, left + colOffset), value);
      }
    } else if (patch.op === "setBlock") {
      const [top, left] = cornersOf(patch.range);
      const { block } = patch;
      const sources = packedSources(block);
      for (let offset = 0; offset < block.values.length; offset++) {
        const row = top + Math.floor(offset / block.colCount);
        const col = left + (offset % block.colCount);
        cells.set(cell_key(row, col), packedCellValue(block, sources, offset));
      }
    }
  }

  return cells;
}

function cell_key(row: number, col: number): string {
  return `${row}:${col}`;
}
