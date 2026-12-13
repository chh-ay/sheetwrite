import type * as defaultEngine from "@sheetwrite/wasm";
import {
  arrayFormulaIndices,
  formulasForXlsxExport,
  formulasFromXlsx,
  formulasToXlsx,
} from "@sheetwrite/wasm";

import { lendEngine, loadEngineFamilies } from "./engine.js";
import { formulaLexes } from "./formula-token-kinds.js";
import type { NamedRangeSnapshot, WorkbookSnapshot } from "./types/document.js";

/** The engine's formula text operations that one XLSX read or write uses. */
export interface XlsxFormulaEngine {
  /**
   * Convert formulas between editor and OOXML spelling, in input order.
   * `"import-legacy"` reads cell formulas that the file does not mark as
   * dynamic arrays, which Excel reads with implicit intersection: they gain
   * `@` where it applies, as `=A1:A10` reads as `=@A1:A10`.
   */
  convert(formulas: string[], direction: "import" | "import-legacy" | "export"): string[];
  /**
   * The indices of the editor-spelling `formulas` that Excel must read as
   * dynamic arrays, ascending: those whose result is an array, and those
   * that read a range as an array where Excel's legacy evaluation would
   * intersect it, such as `=SUM(A1:A3*B1:B3)`. Each is read without a
   * workbook, so a name never counts.
   */
  arrayFormulas(formulas: string[]): Uint32Array;
  /**
   * What `convert(formulas, "export")` and `arrayFormulas(formulas)` return,
   * with each formula read once: what an XLSX writer needs of a workbook's
   * formulas.
   */
  exportFormulas(formulas: string[]): { formulas: string[]; arrayIndices: Uint32Array };
  /** Whether the engine's lexer reads all of `formula`; `copy` changes nothing in text it cannot read. */
  lexes(formula: string): boolean;
  /**
   * The formula as a copy `rowDelta` rows down and `colDelta` columns right
   * holds it: the copy rule that paste and fill use. Relative references
   * move, absolute parts stay, whole columns keep their rows, whole rows keep
   * their columns, and a reference that leaves the sheet becomes `#REF!`.
   */
  copy(formula: string, rowDelta: number, colDelta: number): string;
  /**
   * Why a store would refuse each defined name of `snapshot` that it would
   * refuse, keyed by the snapshot's own entries; names it accepts are absent.
   * Sheetwrite's XLSX reader calls it; your code does not need to.
   *
   * @internal
   */
  refusedNames(snapshot: WorkbookSnapshot): Map<NamedRangeSnapshot, string>;
  /**
   * Why the engine refuses each of the editor-spelling `formulas` it
   * refuses, by index: one that does not parse, or a call Excel refuses at
   * entry, such as `=COUNTIF(1,1)`. Excel removes such a formula from a
   * workbook it opens. Sheetwrite's XLSX reader and writer call it; your
   * code does not need to.
   *
   * @internal
   */
  refusedFormulas(formulas: readonly string[]): Map<number, string>;
}

/**
 * Run `use` with the engine's formula text operations, in one engine
 * session, once the engine's XLSX family has loaded. XLSX codecs can run
 * before `initSheetwrite()`: an initialized document lends its engine, and
 * otherwise a temporary instance releases its memory when `use` returns.
 *
 * @param use - Called once with the formula operations; do not keep them after it returns.
 * @returns A promise of what `use` returned.
 */
export async function withXlsxFormulaEngine<T>(
  use: (formulas: XlsxFormulaEngine) => T,
): Promise<T> {
  await loadEngineFamilies(["xlsx"]);
  return lendEngine((engine) =>
    use({
      convert: (formulas, direction) =>
        direction === "export"
          ? formulasToXlsx(engine, formulas)
          : formulasFromXlsx(engine, formulas, direction === "import-legacy"),
      arrayFormulas: (formulas) => arrayFormulaIndices(engine, formulas),
      exportFormulas: (formulas) => formulasForXlsxExport(engine, formulas),
      lexes: (formula) => formulaLexes(engine, formula),
      copy: (formula, row_delta, col_delta) =>
        engine.translateFormula(formula, row_delta, col_delta),
      refusedNames: (snapshot) => refused_names(engine, snapshot),
      refusedFormulas: (formulas) => refused_formulas(engine, formulas),
    }),
  );
}

/** Why the engine's parser refuses each of `formulas` that it refuses, by index. */
function refused_formulas(
  engine: defaultEngine.EngineInstance,
  formulas: readonly string[],
): Map<number, string> {
  const refused = new Map<number, string>();
  for (const [index, formula] of formulas.entries()) {
    const syntax = engine.checkFormulaSyntax(formula);
    if (syntax === undefined) continue;
    refused.set(index, syntax.message);
    syntax.free();
  }
  return refused;
}

/**
 * Defines each name of `snapshot` in a scratch store that holds the
 * workbook's sheets by name, one cell each: a formula resolves its sheets
 * there as in the real store. A range name is checked against its sheet's
 * size here, and its spelling by defining it on the first sheet's first cell.
 */
function refused_names(
  engine: defaultEngine.EngineInstance,
  snapshot: WorkbookSnapshot,
): Map<NamedRangeSnapshot, string> {
  const refused = new Map<NamedRangeSnapshot, string>();
  const named_ranges = snapshot.workbook.namedRanges ?? [];
  if (named_ranges.length === 0) return refused;

  const scratch = new engine.CellStore();
  try {
    const handles = new Map<string, number>();
    for (const sheet of snapshot.sheets) {
      const handle = scratch.addSheet(1, 1);
      scratch.setSheetName(handle, sheet.id, sheet.name);
      handles.set(sheet.id, handle);
    }
    const refusal = (named: NamedRangeSnapshot): string | undefined => {
      const scope = named.scope === undefined ? -1 : (handles.get(named.scope) ?? -1);
      if (named.range === undefined) {
        if (scratch.setNamedFormula(named.name, scope, named.formula)) return undefined;
        const syntax = engine.checkFormulaSyntax(named.formula);
        if (syntax !== undefined) {
          return `its formula ${named.formula} does not parse: ${syntax.message}`;
        }
      }
      if (!scratch.setNamedRange(named.name, scope, 0, 0, 0, 0, 0)) {
        return `Sheetwrite does not accept ${named.name} as a name`;
      }
      if (named.range === undefined) {
        return `its formula ${named.formula} refers to a sheet the workbook does not have`;
      }
      const { sheet: sheet_id, end } = named.range;
      const sheet = snapshot.sheets.find((candidate) => candidate.id === sheet_id);
      if (sheet === undefined) return "its range is on no sheet of the workbook";
      return end.row < sheet.rowCount && end.col < sheet.columns.length
        ? undefined
        : `its range ends outside sheet ${sheet.name}`;
    };
    for (const named of named_ranges) {
      const reason = refusal(named);
      if (reason !== undefined) refused.set(named, reason);
    }
  } finally {
    scratch.free();
  }
  return refused;
}
