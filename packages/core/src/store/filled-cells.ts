import type { CellStore } from "@sheetwrite/wasm";

import { tooManyFilledCells } from "../filled-cells-text.js";
import { editedCells } from "../operation-facts.js";
import { cellCount } from "../range-pieces.js";
import { decodeRestoreBlock } from "../restore-block.js";
import type { CellValue } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { ColumnarData } from "../types/data.js";
import type {
  DocumentOp,
  MutationIssue,
  PackedCellBlock,
  SheetSnapshot,
  Workbook,
  WorkbookSnapshot,
} from "../types/document.js";
import type { SnapshotCells } from "../xlsx-cells.js";
import { normalizedRange } from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";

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
  constructor(
    private readonly engine: () => CellStore,
    private readonly sheets: SheetRegistry,
  ) {}

  /**
   * Why this person's edit is refused: it would fill more cells than `max`.
   *
   * Someone else's edit is never refused for it, nor an undo: everyone else has
   * those cells, so refusing them here would leave two different documents. An
   * edit that fills no more cells than before always works, also in a workbook
   * that other people's edits took past `max`.
   */
  issue(operations: readonly DocumentOp[], max: number): FilledCellsIssue | undefined {
    const at_most = operations.reduce((total, operation) => total + cells_written(operation), 0);
    if (at_most === 0 || this.engine().storedCellsAtMost() + at_most <= max) return undefined;

    // That counted empty cells too, and cells that are filled already.
    const added = this.added(operations);
    if (added <= 0) return undefined;

    const actual = this.engine().storedCells() + added;
    if (actual <= max) return undefined;

    return {
      kind: "resource-limit",
      severity: "error",
      resource: "filled-cells",
      actual,
      max,
      message: tooManyFilledCells(actual, max).text,
    };
  }

  /** How many more cells the workbook has filled after the operations. */
  private added(operations: readonly DocumentOp[]): number {
    let added = 0;
    // A paste writes the values of a range and then its formats: the same cells twice.
    const by_range = new Map<string, number>();
    for (const operation of operations) {
      if (cells_written(operation) === 0) continue;

      const range = editedCells(operation);
      if (range === null) {
        added += cells_written(operation);
        continue;
      }

      const { sheet, start, end } = normalizedRange(range);
      const key = JSON.stringify([sheet, start.row, start.col, end.row, end.col]);
      const more = cells_filled(operation) - this.within(range);
      by_range.set(key, Math.max(more, by_range.get(key) ?? more));
    }

    for (const more of by_range.values()) added += more;
    return added;
  }

  /** A sheet that the same edit adds has none yet. */
  private within(range: Range): number {
    const { sheet, start, end } = normalizedRange(range);
    if (!this.sheets.isBound(sheet)) return 0;

    const handle = this.sheets.handleOf(sheet);
    return this.engine().storedCellsIn(handle, start.row, start.col, end.row, end.col);
  }
}

/** The most cells that the operation fills, without a look at them. */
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
      return operation.style === null ? 0 : cellCount(normalizedRange(operation.range));
    case "addSheet":
      return filledCellsOf(operation.sheet);
    default:
      return 0;
  }
}

/** The cells that the operation leaves filled, of those it writes. */
function cells_filled(operation: DocumentOp): number {
  switch (operation.op) {
    case "set":
      return is_empty(operation.value) && operation.style === undefined ? 0 : 1;
    case "setBlock":
      return filled_in_block(operation.block);
    case "restoreBlock":
      return filled_in_block(decodeRestoreBlock(operation));
    default:
      return cells_written(operation);
  }
}

function is_empty(value: CellValue): boolean {
  return value.kind === "literal" && value.value === null;
}

/** Counts a cell with a format as filled, as the engine does. */
function filled_in_block({ values, formulas, styleIds: style_ids }: PackedCellBlock): number {
  if (style_ids !== undefined) return values.length;

  let filled = 0;
  for (const value of values) if (value !== null) filled += 1;
  for (const [offset] of formulas ?? []) if (values[offset] === null) filled += 1;
  return filled;
}
