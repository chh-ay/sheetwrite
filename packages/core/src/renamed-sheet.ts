// What a sheet's new name changes in the rest of the workbook: the formulas
// of conditional formats and data validation rules that name the sheet take
// the new name, as Excel rewrites them. The store applies the rewrite when
// it renames the sheet; the document controller records what an undo needs.

import { rewriteRuleFormulas, ruleFormulaRestores } from "./rule-formulas.js";
import { renameSheetReferences } from "./sheet-reference.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";

/**
 * Write the name `to` where a rule formula of `sheets` names the sheet
 * called `from`, the renamed sheet's own rules included. Returns the sheets
 * with a changed conditional format: the engine holds those rules parsed,
 * so the caller sends them again.
 */
export function renameSheetInRules(sheets: readonly Sheet[], from: string, to: string): SheetId[] {
  return sheets
    .filter((owner) =>
      rewriteRuleFormulas(owner, (formula) => renameSheetReferences(formula, from, to)),
    )
    .map((owner) => owner.id);
}

/**
 * The operations that give the rule formulas of `sheets` back their text
 * once the sheet is called `from` again. Renaming back writes the name as a
 * reference spells it; these restore what the author wrote, such as
 * `'data'!A1` for `Data!A1`.
 */
export function renamedSheetRestores(
  sheets: readonly Sheet[],
  from: string,
  to: string,
): DocumentOp[] {
  return sheets.flatMap((owner) =>
    ruleFormulaRestores(owner, (formula) => renameSheetReferences(formula, from, to)),
  );
}
