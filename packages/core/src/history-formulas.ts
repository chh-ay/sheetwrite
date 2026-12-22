// Formulas saved in an undo step, changed as the sheet's own are by someone else's edits.

import { type FormulaAxisEdit, lineEditNumbers } from "./a1.js";
import { type AxisChange, isSwap } from "./axis-resize.js";
import { getEngine } from "./engine.js";
import type { CellValue } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/** What someone else changed on a sheet that formulas read. */
export type FormulaChange =
  | {
      readonly kind: "lines";
      readonly sheet: SheetId;
      /** The name that the formulas use for the sheet. */
      readonly sheetName: string;
      /** Row and column edits, as the engine's `formulaAfterEdit` takes them. */
      readonly edits: number[];
    }
  | { readonly kind: "renamed"; readonly from: string; readonly to: string };

/** The edit as it was made: a range follows the lines that moved, not those they passed. */
export function formulaEdit(change: AxisChange): FormulaAxisEdit {
  if (!isSwap(change)) return { kind: "shift", at: change.at, delta: change.delta };

  const { at, first, second } = change;
  return change.moved === "first"
    ? { kind: "move", from: at, count: first, to: at + second }
    : { kind: "move", from: at + first, count: second, to: at };
}

export function linesChange(change: AxisChange, sheetName: string): FormulaChange {
  const lines = change.axis === "row" ? "row" : "column";
  const edits = lineEditNumbers(lines, formulaEdit(change));

  return { kind: "lines", sheet: change.sheet, sheetName, edits };
}

/**
 * Edits of one sheet join, so each formula is read once for all of them. Edits of other sheets
 * between them don't matter to its references; a new name for a sheet does.
 */
export function addChange(changes: FormulaChange[], change: FormulaChange): void {
  if (change.kind === "renamed") {
    changes.push(change);
    return;
  }

  for (let index = changes.length - 1; index >= 0; index--) {
    const earlier = changes[index]!;
    if (earlier.kind === "renamed") break;
    if (earlier.sheet !== change.sheet || earlier.sheetName !== change.sheetName) continue;

    earlier.edits.push(...change.edits);
    return;
  }

  changes.push({ ...change, edits: [...change.edits] });
}

/** The formula `source` of a cell on `sheet`, after a change. */
type FormulaFollower = (source: string, sheet: SheetId | undefined) => string;

function formula_follower(change: FormulaChange): FormulaFollower {
  const engine = getEngine();

  if (change.kind === "renamed") {
    return (source) => engine.renameFormulaSheet(source, change.from, change.to);
  }

  const edits = Uint32Array.from(change.edits);
  return (source, sheet) =>
    engine.formulaAfterEdit(source, change.sheetName, sheet === change.sheet, edits);
}

export function withFollowedFormulas(operation: DocumentOp, change: FormulaChange): DocumentOp {
  const follow = formula_follower(change);

  switch (operation.op) {
    case "set": {
      const value = followed_value(operation.value, operation.addr.sheet, follow);
      return value === operation.value ? operation : { ...operation, value };
    }

    case "setRange":
      return {
        ...operation,
        cells: followed_cells(operation.cells, operation.range.sheet, follow),
      };

    case "setBlock": {
      const { block, range } = operation;
      if (!block.formulas?.length) return operation;

      const formulas = block.formulas.map(([offset, source]): [number, string] => [
        offset,
        follow(source, range.sheet),
      ]);
      return { ...operation, block: { ...block, formulas } };
    }

    case "addSheet": {
      const { sheet } = operation;
      const cells = sheet.cells.map((block) => ({
        ...block,
        cells: followed_cells(block.cells, sheet.id, follow),
      }));
      return { ...operation, sheet: { ...sheet, cells } };
    }

    case "setNamedRange": {
      const { namedRange: name } = operation;
      if (name.formula === undefined) return operation;

      const formula = follow(name.formula, name.scope);
      return { ...operation, namedRange: { ...name, formula } };
    }

    default:
      return operation;
  }
}

function followed_cells<Cell extends { value: CellValue }>(
  cells: Cell[],
  sheet: SheetId,
  follow: FormulaFollower,
): Cell[] {
  return cells.map((cell) => {
    const value = followed_value(cell.value, sheet, follow);
    return value === cell.value ? cell : { ...cell, value };
  });
}

function followed_value(value: CellValue, sheet: SheetId, follow: FormulaFollower): CellValue {
  return value.kind === "formula" ? { ...value, src: follow(value.src, sheet) } : value;
}
