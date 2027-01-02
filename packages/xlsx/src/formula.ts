import type { SheetSnapshot, WorkbookSnapshot, XlsxFormulaEngine } from "@sheetwrite/core";
import { mapPredicateFormulas, withXlsxFormulaEngine } from "@sheetwrite/core/codec";

/**
 * Distinct formula sources by the table their conversion depends on (see
 * `formulaTable`), `""` for none.
 */
export type FormulaSources = Map<string, Set<string>>;

/** The conversion of each source of a `FormulaSources`. */
export type FormulaSpellings = ReadonlyMap<string, ReadonlyMap<string, string>>;

/**
 * The name of the table that decides how the formula of a cell is spelled,
 * `""` for none. A file names the table of every table reference, and Excel
 * leaves it out of one inside that table: `Sales[[#This Row],[Price]]` in
 * the file is `[@Price]` in `Sales` and `Sales[@Price]` beside it.
 */
export function formulaTable(
  sheet: SheetSnapshot,
  source: string,
  row: number,
  col: number,
): string {
  if (sheet.tables === undefined || !source.includes("[")) return "";
  const holder = sheet.tables.find(
    ({ range: { start, end } }) =>
      row >= start.row && row <= end.row && col >= start.col && col <= end.col,
  );
  return holder?.name ?? "";
}

/** Add `source`, whose conversion depends on `table`. */
export function addFormulaSource(sources: FormulaSources, source: string, table = ""): void {
  const held = sources.get(table);
  if (held) held.add(source);
  else sources.set(table, new Set([source]));
}

/**
 * The distinct cell, defined-name and conditional-format formula sources
 * of a workbook.
 */
export function workbookFormulaSources(snapshot: WorkbookSnapshot): FormulaSources {
  const sources: FormulaSources = new Map();
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        if (cell.value.kind !== "formula") continue;
        const { src } = cell.value;
        const row = block.startRow + cell.rowOffset;
        const col = block.startCol + cell.colOffset;
        addFormulaSource(sources, src, formulaTable(sheet, src, row, col));
      }
    }
    for (const rule of sheet.conditionalFormats ?? []) {
      mapPredicateFormulas(rule.when, (formula) => {
        addFormulaSource(sources, formula);
        return formula;
      });
    }
  }
  for (const named of snapshot.workbook.namedRanges ?? []) {
    if (named.formula !== undefined) addFormulaSource(sources, named.formula);
  }
  return sources;
}

/** The conversion of `source`, whose conversion depends on `table`. */
export function formulaSpelling(
  spellings: FormulaSpellings | undefined,
  source: string,
  table = "",
): string {
  const result = spellings?.get(table)?.get(source);
  if (result === undefined) throw new Error("Workbook formula was not converted");
  return result;
}

/**
 * The conversion of a conditional-format formula, with the `=` that rule
 * formulas keep in both spellings.
 */
export function ruleFormulaSpelling(
  spellings: FormulaSpellings | undefined,
  formula: string,
): string {
  const result = formulaSpelling(spellings, formula);
  return result.startsWith("=") ? result : `=${result}`;
}

/** The conversion of every source, from one engine call per table. */
export function convertFormulaSources(
  engine: XlsxFormulaEngine,
  sources: FormulaSources,
  direction: Parameters<XlsxFormulaEngine["convert"]>[1],
): FormulaSpellings {
  const spellings = new Map<string, ReadonlyMap<string, string>>();
  for (const [table, held] of sources) {
    const formulas = [...held];
    spellings.set(table, paired(formulas, engine.convert(formulas, direction, { holder: table })));
  }
  return spellings;
}

/** Each of `formulas` with the conversion at its index. */
function paired(formulas: readonly string[], converted: readonly string[]): Map<string, string> {
  const results = new Map<string, string>();
  for (const [index, source] of formulas.entries()) {
    const result = converted[index];
    if (result === undefined) throw new Error("Missing converted workbook formula");
    results.set(source, result);
  }
  return results;
}

/** Quoted text, which no OOXML spelling rule changes. */
const XLSX_STRING = String.raw`"(?:[^"]|"")*"`;
/** A cell reference with an optional sheet qualifier, such as `A1` or `'My Sheet'!$B$2`. */
const XLSX_CELL = String.raw`(?:(?:'(?:[^']|'')+'|[A-Za-z_][A-Za-z0-9_.]*)!)?\$?[A-Za-z]{1,3}\$?[0-9]+(?![A-Za-z0-9_.(#\[])`;
/** A number, never split: digits, a dot or a letter cannot follow it. */
const XLSX_NUMBER = String.raw`(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[Ee][+-]?[0-9]+)?(?![0-9.A-Za-z_])`;
/** Range, arithmetic, text and comparison operators, and spaces. */
const XLSX_OPERATOR = "[-+*/^&=<>%: ]";
/**
 * Sources made only of cell and range references, numbers, quoted text and
 * operators. The engine's OOXML spelling rules change only function names,
 * local names, spill references and table references, none of which can occur
 * here, so these sources are their own OOXML spelling.
 */
const PLAIN_XLSX_FORMULA = new RegExp(
  `^=?(?:${XLSX_STRING}|${XLSX_CELL}|${XLSX_NUMBER}|${XLSX_OPERATOR})*$`,
);

/** What the writer needs to know of a workbook's formulas. */
export interface ExportFormulas {
  /** The OOXML spelling of each formula source of the workbook. */
  readonly formulas: FormulaSpellings;
  /** The sources whose result is an array, which Excel needs marked as dynamic arrays. */
  readonly arrayFormulas: ReadonlySet<string>;
  /**
   * Why the engine refuses each source it refuses: one that does not parse,
   * or a call Excel refuses at entry. Excel would remove such a formula, so
   * its cell is written as its value.
   */
  readonly refusedFormulas: ReadonlyMap<string, string>;
}

/**
 * Convert the workbook's distinct formula sources to OOXML spelling and find
 * those whose result is an array and those the engine refuses, in one engine
 * session. Plain sources keep their spelling, and only a range can make one
 * an array, so a plain source without `:` skips the engine; a workbook with
 * no other formula leaves the engine unloaded.
 */
export async function exportWorkbookFormulas(snapshot: WorkbookSnapshot): Promise<ExportFormulas> {
  const formulas = new Map<string, Map<string, string>>();
  const pending: [table: string, sources: string[]][] = [];
  for (const [table, sources] of workbookFormulaSources(snapshot)) {
    const spelled = new Map<string, string>();
    const unread: string[] = [];
    for (const source of sources) {
      if (source.includes(":") || !PLAIN_XLSX_FORMULA.test(source)) unread.push(source);
      else spelled.set(source, source);
    }
    formulas.set(table, spelled);
    if (unread.length > 0) pending.push([table, unread]);
  }

  const array_formulas = new Set<string>();
  const refused_formulas = new Map<string, string>();
  if (pending.length > 0) {
    const names = snapshot.sheets.flatMap((sheet) => sheet.tables?.map(({ name }) => name) ?? []);
    const definedNames = (snapshot.workbook.namedRanges ?? []).map(({ name }) => name);
    await withXlsxFormulaEngine((engine) => {
      for (const [table, sources] of pending) {
        const exported = engine.exportFormulas(sources, { names, holder: table, definedNames });
        const spelled = formulas.get(table);
        for (const [source, result] of paired(sources, exported.formulas)) {
          spelled?.set(source, result);
        }
        for (const index of exported.arrayIndices) {
          const source = sources[index];
          if (source !== undefined) array_formulas.add(source);
        }
        for (const [index, reason] of engine.refusedFormulas(sources)) {
          const source = sources[index];
          if (source !== undefined) refused_formulas.set(source, reason);
        }
      }
    });
  }
  return { formulas, arrayFormulas: array_formulas, refusedFormulas: refused_formulas };
}
