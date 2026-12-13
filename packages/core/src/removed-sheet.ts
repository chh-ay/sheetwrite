// What a removed sheet leaves in the rest of the workbook, and what an undo
// of the removal puts back there. The store applies the first when it
// removes the sheet; the document controller records the second before.

import { getEngine } from "./engine.js";
import { sheetNameKey } from "./name-key.js";
import { rewriteRuleFormulas, ruleFormulaRestores } from "./rule-formulas.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet, Workbook } from "./types/document.js";

/** The removed sheet: its ID, and the name formulas know it by. */
interface RemovedSheet {
  readonly id: SheetId;
  readonly name: string;
}

/** `formula` with its references to the sheet called `name` as `#REF!`, as Excel shows them. */
const without_sheet =
  (name: string) =>
  (formula: string): string =>
    getEngine().removeFormulaSheet(formula, name);

/**
 * Drop what `owner` holds about the removed sheet: a hyperlink into it goes,
 * and a reference to it in a formula of a conditional format or a data
 * validation rule becomes `#REF!`. Returns whether a conditional format
 * changed: the engine holds those rules parsed, so the caller sends them
 * again.
 */
export function forgetRemovedSheet(owner: Sheet, removed: RemovedSheet): boolean {
  owner.hyperlinks = owner.hyperlinks?.filter(
    (hyperlink) =>
      hyperlink.target.kind !== "internal" || hyperlink.target.range.sheet !== removed.id,
  );
  return rewriteRuleFormulas(owner, without_sheet(removed.name));
}

/**
 * The operations that restore, once the sheet is added back, what its
 * removal changes outside it: the defined names that go or turn into
 * `#REF!`, and the rule formulas `forgetRemovedSheet` rewrites.
 */
export function removedSheetRestores(workbook: Workbook, removed: RemovedSheet): DocumentOp[] {
  const restores: DocumentOp[] = [];
  // A name whose text holds the sheet name may refer to it; restoring one
  // that does not is harmless.
  const sheet_name = sheetNameKey(removed.name);
  for (const named_range of workbook.namedRanges ?? []) {
    if (
      named_range.scope === removed.id ||
      (named_range.range === undefined
        ? sheetNameKey(named_range.formula).replaceAll("''", "'").includes(sheet_name)
        : named_range.range.sheet === removed.id)
    ) {
      restores.push({ op: "setNamedRange", namedRange: { ...named_range } });
    }
  }
  // The removed sheet's own rules come back with its snapshot.
  for (const owner of workbook.sheets) {
    if (owner.id !== removed.id) {
      restores.push(...ruleFormulaRestores(owner, without_sheet(removed.name)));
    }
  }
  return restores;
}
