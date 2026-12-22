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
        `row 2 inserted: ${engine.shiftFormulaAxis(formula, false, 1, 1)}`,
        `column B deleted: ${engine.shiftFormulaAxis(formula, true, 1, -1)}`,
        `row 1 moved to row 5: ${engine.moveFormulaAxis(formula, false, 0, 1, 4)}`,
        `A1:B2 cut to D4: ${engine.moveFormulaCells(formula, 0, 0, 2, 2, 3, 3, false)}`,
        `column renamed: ${engine.renameStructuredReference(formula, "Sales", "Units", "Pieces")}`,
        `sheet removed: ${engine.removeFormulaSheet(formula, "Data")}`,
      ];
    }),
  ];
}
