import { getEngine, requestEngineFamilies } from "../engine.js";
import type { DataValidationRule, Sheet } from "../types/document.js";
import { mapValidationFormulas } from "../validation-rule.js";

/** Rule lists and rules whose code was asked for; a change makes new ones. */
const asked = new WeakSet<readonly DataValidationRule[] | DataValidationRule>();

/**
 * Starts loading the engine code that formulas wait for, and the code of new
 * validation rules in `sheets`: a rule runs only when it checks an entry, and
 * lets the entry pass while its code is missing. It runs as a store opens and
 * after each change, so it also tries code again that failed to load.
 */
export function requestMissingCode(sheets: readonly Sheet[]): void {
  for (const { validationRules: rules } of sheets) {
    if (rules === undefined || asked.has(rules)) continue;

    asked.add(rules);
    for (const rule of rules) {
      if (asked.has(rule)) continue;

      asked.add(rule);
      mapValidationFormulas(rule.condition, (formula) => {
        getEngine().requestCodeOf(formula);
        return formula;
      });
    }
  }

  requestEngineFamilies({ retry: true });
}
