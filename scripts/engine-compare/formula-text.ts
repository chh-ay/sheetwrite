import type * as Engine from "../../packages/wasm/loader.js";
import type { EngineInstance } from "../../packages/wasm/loader.js";

/** How far a formula is copied: near, up and left past the first cell, and to the last ones. */
const COPIED_BY = [
  [3, 2],
  [-1, -1],
  [-7, 0],
  [0, -4],
  [1_048_570, 0],
  [0, 16_380],
] as const;

/** The formula written to its XLSX spelling and read back. */
export function xlsxRoundTrip(
  module: typeof Engine,
  engine: EngineInstance,
  formula: string,
): string {
  const [read = ""] = module.formulasFromXlsx(engine, module.formulasToXlsx(engine, [formula]));
  return read;
}

/** What builds before 0.9.0 export in place of `formulaAfterEdit`. */
interface EarlierEdits {
  shiftFormulaAxis(source: string, columns: boolean, at: number, delta: number): string;
  moveFormulaAxis(
    source: string,
    columns: boolean,
    from: number,
    count: number,
    to: number,
  ): string;
  moveFormulaCells(
    source: string,
    ...block_and_target: [number, number, number, number, number, number, boolean]
  ): string;
}

/** Four edits of the formula's own sheet, with the functions that `engine` has. */
function edited_formulas(engine: EngineInstance) {
  if ("shiftFormulaAxis" in engine) {
    const {
      shiftFormulaAxis: shift_axis,
      moveFormulaAxis: move_axis,
      moveFormulaCells: move_cells,
    } = engine as unknown as EarlierEdits;

    return {
      row_inserted: (formula: string) => shift_axis(formula, false, 1, 1),
      column_deleted: (formula: string) => shift_axis(formula, true, 1, -1),
      row_moved: (formula: string) => move_axis(formula, false, 0, 1, 4),
      block_cut: (formula: string) => move_cells(formula, 0, 0, 2, 2, 3, 3, false),
    };
  }

  const after = (edit: number[]) => (formula: string) =>
    engine.formulaAfterEdit(formula, "", true, Uint32Array.from(edit));

  return {
    row_inserted: after([0, 1, 1]),
    column_deleted: after([4, 1, 1]),
    row_moved: after([2, 0, 1, 4]),
    block_cut: after([6, 0, 0, 2, 2, 3, 3]),
  };
}

/**
 * What the engine's formula text functions give for each formula, one line
 * per formula and function: the syntax check, the tokens the editor colours,
 * the rewrites an edit applies, and the XLSX spelling both ways.
 */
export function formulaTextFacts(
  module: typeof Engine,
  engine: EngineInstance,
  formulas: readonly string[],
): string[] {
  const exported = module.formulasForXlsxExport(engine, formulas);
  const imported = module.formulasFromXlsx(engine, formulas, true);
  const edited = edited_formulas(engine);

  return [
    `dynamic arrays: ${exported.arrayIndices.join(" ")}`,
    ...formulas.flatMap((formula, index) => {
      const error = engine.checkFormulaSyntax(formula);
      const syntax = error
        ? `${error.from}-${error.to} ${error.incomplete ? "incomplete " : ""}${error.message}`
        : "ok";
      error?.free();

      return [
        `syntax: ${syntax}`,
        `tokens: ${engine.formulaTokens(formula).join(" ")}`,
        `to XLSX: ${exported.formulas[index]}`,
        `from legacy XLSX: ${imported[index]}`,
        ...COPIED_BY.map(
          ([rows, cols]) =>
            `copied ${rows} rows and ${cols} columns on: ${engine.translateFormula(formula, rows, cols)}`,
        ),
        `row 2 inserted: ${edited.row_inserted(formula)}`,
        `column B deleted: ${edited.column_deleted(formula)}`,
        `row 1 moved to row 5: ${edited.row_moved(formula)}`,
        `A1:B2 cut to D4: ${edited.block_cut(formula)}`,
        `column renamed: ${engine.renameStructuredReference(formula, "Sales", ["Units"], ["Pieces"])}`,
        `sheet removed: ${engine.removeFormulaSheet(formula, "Data")}`,
      ];
    }),
  ];
}
