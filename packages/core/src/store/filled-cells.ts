import type { CellStore } from "@sheetwrite/wasm";

import { tooManyFilledCells } from "../filled-cells-text.js";
import { cellCount } from "../range-pieces.js";
import type { SheetId } from "../types/coordinates.js";
import type { ColumnarData } from "../types/data.js";
import type {
  DocumentOp,
  MutationIssue,
  SheetSnapshot,
  Workbook,
  WorkbookSnapshot,
} from "../types/document.js";
import type { Style } from "../types/style.js";
import type { SnapshotCells } from "../xlsx-cells.js";
import { normalizedRange } from "./ranges.js";

type FilledCellsIssue = Extract<MutationIssue, { kind: "resource-limit" }>;

/** The sheet's cells that have content or a format of their own. */
export function filledCellsOf(sheet: Pick<SheetSnapshot, "cells">): number {
  return sheet.cells.reduce((total, block) => total + block.cells.length, 0);
}

/** The most cells that the data fills. */
function columnar_cells(data: ColumnarData): number {
  return Object.values(data.columns).reduce(
    (total, column) => total + Math.min(column.length, data.rowCount),
    0,
  );
}

const EXPECTED = new WeakMap<Workbook, ReadonlyMap<SheetId, number>>();

/**
 * Notes how many cells the snapshot is about to fill, for the store built from
 * `workbook`: large sheets with few cells then take little memory from the start.
 */
export function expectFilledCells(
  workbook: Workbook,
  snapshot: WorkbookSnapshot,
  file?: SnapshotCells,
): void {
  const counts = new Map(snapshot.sheets.map((sheet) => [sheet.id, filledCellsOf(sheet)]));
  // An XLSX file's cells aren't in the snapshot: the engine has read them already.
  const in_file = file?.cells.cellCounts();
  file?.sheets.forEach((sheet, place) => {
    if (sheet !== undefined) counts.set(sheet, (counts.get(sheet) ?? 0) + (in_file?.[place] ?? 0));
  });

  EXPECTED.set(workbook, counts);
}

/** The cells that a new store is about to fill: those of `data`, or what {@link expectFilledCells} noted. */
export function cellsToFill(workbook: Workbook, data: ColumnarData | undefined): number {
  if (data) return columnar_cells(data);
  return [...(EXPECTED.get(workbook)?.values() ?? [])].reduce((total, cells) => total + cells, 0);
}

/** `undefined` when nobody knows, as for a sheet that an app fills later. */
export function expectedFilledCells(workbook: Workbook, sheet: SheetId): number | undefined {
  return EXPECTED.get(workbook)?.get(sheet);
}

/** The cells of a store that have content or a format of their own. */
export class FilledCells {
  /**
   * No more cells than this are filled. Counting looks at every cell, too slow
   * for each typed one, so this follows from the last count.
   */
  private at_most = Infinity;

  constructor(
    private readonly engine: () => CellStore,
    /** Whether a change of format fills cells that have none. */
    private readonly formats_plain_cells: (change: Style) => boolean,
  ) {}

  /** Takes note of operations that were applied, whoever made them. */
  applied(operations: readonly DocumentOp[]): void {
    // What the others may fill isn't known here.
    this.at_most = operations.every(({ op }) => CELL_OPERATIONS.has(op))
      ? this.at_most + most_cells_written(operations)
      : Infinity;
  }

  /**
   * Why this person's edit is refused before it is applied: whatever it frees,
   * it fills more cells than `max`. A format for a whole sheet is one of those.
   */
  issueBefore(operations: readonly DocumentOp[], max: number): FilledCellsIssue | undefined {
    const at_least = filled_at_least(operations, this.formats_plain_cells);
    if (at_least <= max || this.engine().storedCells() >= at_least) return undefined;
    return filled_cells_issue(at_least, max);
  }

  /**
   * How many cells are filled now, when the edit may take the workbook past
   * `max`; `undefined` when it surely doesn't. Only applying such an edit tells,
   * because its operations change each other's cells. {@link issueAfter} then
   * says whether to take it back.
   */
  countNearLimit(operations: readonly DocumentOp[], max: number): number | undefined {
    const written = most_cells_written(operations);
    if (written === 0 || this.at_most + written <= max) return undefined;

    // The engine's quick answer counts empty cells too.
    if (this.engine().storedCellsAtMost() + written <= max) return undefined;

    this.at_most = this.engine().storedCells();
    return this.at_most + written > max ? this.at_most : undefined;
  }

  /**
   * Why the edit just applied has to be taken back; `before` is what
   * {@link countNearLimit} gave.
   *
   * Someone else's edit is never refused for it, nor an undo: everyone else has
   * those cells, so refusing them here would leave two different documents. An
   * edit that fills no more cells than before always works, also in a workbook
   * that other people's edits took past `max`.
   */
  issueAfter(before: number | undefined, max: number): FilledCellsIssue | undefined {
    if (before === undefined) return undefined;

    const filled = this.engine().storedCells();
    return filled > max && filled > before ? filled_cells_issue(filled, max) : undefined;
  }
}

function filled_cells_issue(actual: number, max: number): FilledCellsIssue {
  return {
    kind: "resource-limit",
    severity: "error",
    resource: "filled-cells",
    actual,
    max,
    message: tooManyFilledCells(actual, max).text,
  };
}

/** These fill the cells that they write and no others. */
const CELL_OPERATIONS: ReadonlySet<DocumentOp["op"]> = new Set([
  "set",
  "setRange",
  "setBlock",
  "restoreBlock",
  "setRangeStyle",
  "clearRange",
]);

/** The most cells that the operations fill, without a look at them. */
function most_cells_written(operations: readonly DocumentOp[]): number {
  return operations.reduce((total, operation) => total + cells_written(operation), 0);
}

/** The most cells that the operation fills. */
function cells_written(operation: DocumentOp): number {
  switch (operation.op) {
    case "set":
      return 1;
    case "setRange":
      return operation.cells.length;
    case "setBlock":
    case "restoreBlock":
      return cellCount(normalizedRange(operation.range));
    case "setRangeStyle":
      return operation.style !== null ? cellCount(normalizedRange(operation.range)) : 0;
    case "addSheet":
      return filledCellsOf(operation.sheet);
    default:
      return 0;
  }
}

/**
 * How many cells are filled after the operations, whatever there was before.
 * Only formats count: they take little room in an edit, however many cells
 * they fill. Every other operation carries what it writes.
 */
function filled_at_least(
  operations: readonly DocumentOp[],
  formats_plain_cells: (style: Style) => boolean,
): number {
  let filled = 0;
  for (const operation of operations) {
    const written = cells_written(operation);
    // An operation that fills nothing may free any cell, and a value may be empty.
    if (written === 0) filled = 0;
    else if (operation.op !== "setRangeStyle") filled = Math.max(0, filled - written);
    else if (operation.style !== null && formats_plain_cells(operation.style))
      filled = Math.max(filled, written);
    else filled = 0;
  }

  return filled;
}
