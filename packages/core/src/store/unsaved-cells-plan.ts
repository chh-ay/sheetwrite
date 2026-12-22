// Asks the engine whether the unsaved cells of a transaction fit, before anything changes.

import type { CellStore } from "@sheetwrite/wasm";

import { movedCellBounds, patchSheetId } from "../operation-facts.js";
import { restoreBlockFacts } from "../restore-block.js";
import { applySheetLifecycleOperation, createSheetLifecycleState } from "../sheet-lifecycle.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { DocumentOp, MutationIssue } from "../types/document.js";
import { integerAt, normalizedRange } from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";

// The kinds of steps in `crates/engine/src/store/planned_unsaved_cells.rs`.
const CELLS = 0;
const AREA = 1;
const INSERT_LINES = 2;
const REMOVE_LINES = 3;
const MOVE_LINES = 4;
const NEW_SHEET = 5;

const ROWS = 0;
const COLUMNS = 1;

const TOO_MANY = 1;
const OUTSIDE_SHEET = 2;

/** A sheet that the transaction adds has no handle yet, so it counts from here. */
const FIRST_NEW_SHEET = 0x8000_0000;
const MAX_INDEX = 0xffff_ffff;

type CellPlace = readonly [row: number, column: number];

class PlannedSteps {
  readonly numbers: number[] = [];
  /** The operation that each step comes from. */
  readonly operations: number[] = [];

  add(operation: number, ...step: number[]): void {
    this.numbers.push(...step);
    this.operations.push(operation);
  }

  /** The engine skips all of them unless `last`, the end of their range, is on the sheet. */
  addCells(operation: number, sheet: number, last: CellPlace, cells: readonly CellPlace[]): void {
    if (![last, ...cells].flat().every(isIndex)) return;
    this.add(operation, CELLS, sheet, ...last, cells.length);
    for (const [row, column] of cells) this.numbers.push(row, column);
  }
}

function isIndex(value: number): boolean {
  return integerAt(value) && value <= MAX_INDEX;
}

/** What an operation writes on one sheet; a sort or a cut writes all its cells again. */
function writtenAreas(patch: DocumentOp): Range[] {
  switch (patch.op) {
    case "setBlock":
    case "setRangeStyle":
    case "clearRange":
    case "permuteRows":
      return [normalizedRange(patch.range)];
    case "restoreBlock":
      return [restoreBlockFacts(patch).range];
    case "moveCells":
      return movedCellBounds(patch);
    default:
      return [];
  }
}

function cellsOfSetRange(patch: Extract<DocumentOp, { op: "setRange" }>): CellPlace[] {
  const { start, end } = normalizedRange(patch.range);
  const places = patch.cells.map(
    (cell): CellPlace => [start.row + cell.rowOffset, start.col + cell.colOffset],
  );
  const areInside = places.every(
    ([row, column]) => row >= start.row && row <= end.row && column >= start.col && column <= end.col,
  );
  // The store doesn't apply it otherwise.
  return areInside ? places : [];
}

function shiftOf(patch: DocumentOp): number[] | null {
  switch (patch.op) {
    case "addRows":
      return [INSERT_LINES, ROWS, patch.at, patch.count];
    case "addColumns":
      return [INSERT_LINES, COLUMNS, patch.at, patch.columns.length];
    case "removeRows":
      return [REMOVE_LINES, ROWS, patch.at, patch.count];
    case "removeColumns":
      return [REMOVE_LINES, COLUMNS, patch.at, patch.count];
    case "moveRows":
      return [MOVE_LINES, ROWS, patch.from, patch.count, patch.to];
    case "moveColumns":
      return [MOVE_LINES, COLUMNS, patch.from, patch.count, patch.to];
    default:
      return null;
  }
}

function outsideSheet(patches: readonly DocumentOp[], operationIndex: number): MutationIssue {
  const operation = patches[operationIndex]?.op;
  return {
    kind: "invalid-operation",
    severity: "error",
    operationIndex,
    message: `${operation} exceeds the current sheet bounds`,
  };
}

/** `null` when they fit. */
export function unsavedCellsIssue(
  wasm: CellStore,
  sheets: SheetRegistry,
  patches: readonly DocumentOp[],
  limit: number,
): MutationIssue | null {
  const lifecycle = createSheetLifecycleState(sheets.workbook.sheets);
  /** `null` for a sheet that the transaction has removed. */
  const changed_sheets = new Map<SheetId, number | null>();
  const sheet_number = (sheet: SheetId): number | null => {
    const changed = changed_sheets.get(sheet);
    if (changed !== undefined) return changed;
    return sheets.handles.has(sheet) ? sheets.handleOf(sheet) : null;
  };
  const steps = new PlannedSteps();
  let new_sheet_count = 0;

  for (const [index, patch] of patches.entries()) {
    if (patch.op === "addSheet") {
      if (applySheetLifecycleOperation(lifecycle, patch)?.ok !== true) continue;
      const { id, rowCount, columns, cells } = patch.sheet;
      const number = FIRST_NEW_SHEET + new_sheet_count;
      new_sheet_count += 1;
      changed_sheets.set(id, number);
      steps.add(index, NEW_SHEET, number, rowCount, columns.length);
      const places = cells.flatMap((block) =>
        block.cells.map(
          (cell): CellPlace => [block.startRow + cell.rowOffset, block.startCol + cell.colOffset],
        ),
      );
      steps.addCells(index, number, [rowCount - 1, columns.length - 1], places);
      continue;
    }
    if (patch.op === "removeSheet") {
      if (applySheetLifecycleOperation(lifecycle, patch)?.ok === true) {
        changed_sheets.set(patch.sheet, null);
      }
      continue;
    }
    // A later `addSheet` can be refused for its name or its place.
    applySheetLifecycleOperation(lifecycle, patch);

    const shift = shiftOf(patch);
    const sheet = patchSheetId(patch);
    if (shift !== null) {
      const number = sheet === null ? null : sheet_number(sheet);
      if (number === null) continue;
      const [kind = 0, ...lines] = shift;
      if (!lines.every(isIndex)) return outsideSheet(patches, index);
      steps.add(index, kind, number, ...lines);
      continue;
    }

    if (patch.op === "set" || patch.op === "setRange") {
      const number = sheet === null ? null : sheet_number(sheet);
      if (number === null) continue;
      if (patch.op === "set") {
        const place: CellPlace = [patch.addr.row, patch.addr.col];
        steps.addCells(index, number, place, [place]);
        continue;
      }

      const { end } = normalizedRange(patch.range);
      steps.addCells(index, number, [end.row, end.col], cellsOfSetRange(patch));
      continue;
    }

    for (const { sheet: target, start, end } of writtenAreas(patch)) {
      const number = sheet_number(target);
      const area = [start.row, start.col, end.row - start.row + 1, end.col - start.col + 1];
      if (number === null || !area.every(integerAt)) continue;
      steps.add(index, AREA, number, ...area.map((value) => Math.min(value, MAX_INDEX)));
    }
  }
  if (steps.numbers.length === 0) return null;

  const [answer, detail = 0] = wasm.plannedUnsavedCells(Uint32Array.from(steps.numbers), limit);
  if (answer === undefined) return null;
  if (answer === OUTSIDE_SHEET) return outsideSheet(patches, steps.operations[detail] ?? 0);
  if (answer !== TOO_MANY) throw new Error("The engine can't read the planned steps");
  return {
    kind: "resource-limit",
    severity: "error",
    resource: "paged-dirty-cells",
    actual: detail,
    max: limit,
    message: `Paged dirty cells exceed the ${limit} cell limit`,
  };
}
