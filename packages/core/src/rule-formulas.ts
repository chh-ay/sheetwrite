// The formulas of a sheet's conditional formats and data validation rules,
// rewritten together when an edit elsewhere changes what they name. The
// document keeps these formulas as text, so core rewrites the text; cell
// formulas and defined names live in the engine, which rewrites its own.

import { mapPredicateFormulas } from "./conditional-format.js";
import { cloneJsonValue } from "./plain-data.js";
import type { ConditionalFormatRule } from "./types/cell.js";
import type { DataValidationRule, DocumentOp, Sheet } from "./types/document.js";
import { mapValidationFormulas } from "./validation-rule.js";

/** The rules of one sheet that a rewrite of their formulas changes. */
interface RewrittenRules {
  /**
   * Every conditional format of the sheet after the rewrite, or undefined
   * when none changed. A conditional format has no ID, so the list is
   * replaced whole.
   */
  readonly conditionalFormats: ConditionalFormatRule[] | undefined;
  /** Each validation rule that changed, after the rewrite. */
  readonly validationRules: DataValidationRule[];
}

function rewritten_rules(owner: Sheet, rewrite: (formula: string) => string): RewrittenRules {
  let changed = false;
  const tracked = (formula: string): string => {
    const next = rewrite(formula);
    changed ||= next !== formula;
    return next;
  };
  const formats = (owner.conditionalFormats ?? []).map((rule) => ({
    ...rule,
    when: mapPredicateFormulas(rule.when, tracked),
  }));
  const formats_changed = changed;

  const validation: DataValidationRule[] = [];
  for (const rule of owner.validationRules ?? []) {
    changed = false;
    const condition = mapValidationFormulas(rule.condition, tracked);
    if (changed) validation.push({ ...rule, condition });
  }
  return {
    conditionalFormats: formats_changed ? formats : undefined,
    validationRules: validation,
  };
}

/**
 * Pass each formula of `owner`'s conditional formats and validation rules
 * through `rewrite` and keep the ones it changes. Returns whether a
 * conditional format changed: the engine holds those rules parsed, so the
 * caller sends them again.
 */
export function rewriteRuleFormulas(owner: Sheet, rewrite: (formula: string) => string): boolean {
  const { conditionalFormats: formats, validationRules: validation } = rewritten_rules(
    owner,
    rewrite,
  );
  if (formats) owner.conditionalFormats = formats;
  if (validation.length > 0) {
    const rewritten = new Map(validation.map((rule) => [rule.id, rule]));
    owner.validationRules = owner.validationRules?.map((rule) => rewritten.get(rule.id) ?? rule);
  }
  return formats !== undefined;
}

/**
 * The operations that give `owner`'s rules back the formulas they have now,
 * for the rules `rewriteRuleFormulas` would change with `rewrite`: what an
 * undo of that rewrite applies.
 */
export function ruleFormulaRestores(
  owner: Sheet,
  rewrite: (formula: string) => string,
): DocumentOp[] {
  const { conditionalFormats: formats, validationRules: validation } = rewritten_rules(
    owner,
    rewrite,
  );
  const changed = new Set(validation.map((rule) => rule.id));
  const restores: DocumentOp[] = [];
  if (formats) {
    restores.push({
      op: "setSheetMeta",
      sheet: owner.id,
      patch: { conditionalFormats: cloneJsonValue(owner.conditionalFormats ?? []) },
    });
  }
  for (const rule of owner.validationRules ?? []) {
    if (changed.has(rule.id)) {
      restores.push({ op: "setValidationRule", sheet: owner.id, rule: cloneJsonValue(rule) });
    }
  }
  return restores;
}
