// What a sheet's new name changes in the rest of the workbook: the formulas
// of conditional formats and data validation rules that name the sheet take
// the new name, as Excel rewrites them. The store applies the rewrite when
// it renames the sheet; the document controller records what an undo needs.

import { getEngine } from "./engine.js";
import { rewriteRuleFormulas, ruleFormulaRestores } from "./rule-formulas.js";
import { renameSheetReferences } from "./sheet-reference.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet, Workbook } from "./types/document.js";

/**
 * Write the name `to` where a rule formula of `sheets` names the sheet
 * called `from`, the renamed sheet's own rules included. The engine holds
 * conditional formats parsed, so `engine_rules` hears of each sheet with a
 * changed one and sends its rules again; the engine has the new name by then.
 */
export function renameSheetInRules(
  sheets: readonly Sheet[],
  from: string,
  to: string,
  engine_rules: { conditionalRulesChanged(sheet: SheetId): void },
): void {
  for (const owner of sheets) {
    if (rewriteRuleFormulas(owner, (formula) => renameSheetReferences(formula, from, to))) {
      engine_rules.conditionalRulesChanged(owner.id);
    }
  }
}

/**
 * The operations that give defined names and rule formulas back their text
 * once the sheet is called `from` again, where the rename there and back
 * writes another one: `Data!A1` for `'data'!A1`, and for a reference that
 * was waiting for a sheet called `to`.
 */
export function renamedSheetRestores(workbook: Workbook, from: string, to: string): DocumentOp[] {
  const engine = getEngine();
  const restores: DocumentOp[] = [];
  for (const named_range of workbook.namedRanges ?? []) {
    const { formula } = named_range;
    if (formula === undefined) continue;

    const renamed = engine.renameFormulaSheet(formula, from, to);
    if (engine.renameFormulaSheet(renamed, to, from) !== formula) {
      restores.push({ op: "setNamedRange", namedRange: { ...named_range } });
    }
  }

  const there_and_back = (formula: string): string =>
    renameSheetReferences(renameSheetReferences(formula, from, to), to, from);
  for (const owner of workbook.sheets) {
    restores.push(...ruleFormulaRestores(owner, there_and_back));
  }
  return restores;
}
