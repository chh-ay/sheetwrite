// Formulas saved in an undo step, changed as the sheet's own are by someone else's row or column edit.

import type { AxisResize } from "./axis-resize.js";
import { getEngine } from "./engine.js";
import type { CellValue } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/** The formula `source` of a cell on `sheet`, after one edit. */
export type FormulaFollower = (source: string, sheet: SheetId | undefined) => string;

export function formulaFollower(edit: AxisResize, sheet_name: string): FormulaFollower {
  const kind = (edit.axis === "row" ? 0 : 3) + (edit.delta < 0 ? 1 : 0);
  const change = new Uint32Array([kind, edit.at, Math.abs(edit.delta)]);
  const engine = getEngine();

  return (source, sheet) =>
    engine.formulaAfterEdit(source, sheet_name, sheet === edit.sheet, change);
}

export function renamedSheetFollower(from: string, to: string): FormulaFollower {
  const engine = getEngine();

  return (source) => engine.renameFormulaSheet(source, from, to);
}

export function withFollowedFormulas(operation: DocumentOp, follow: FormulaFollower): DocumentOp {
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
