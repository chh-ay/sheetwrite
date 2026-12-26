// Really wanted: setObject from the dialog, which then writes a rule as the workbook holds it.
import type {
  DataValidationComparison,
  DataValidationCondition,
  DataValidationRule,
} from "../types/document.js";
import { mergeArea } from "./object-changes.js";
import { normalizedRange } from "./ranges.js";

const SLOP_COMPARISONS = {
  equal: "equal",
  notEqual: "notEqual",
  greaterThan: "greater",
  lessThan: "less",
  greaterThanOrEqual: "greaterOrEqual",
  lessThanOrEqual: "lessOrEqual",
} as const;

function slop_compared(comparison: DataValidationComparison | undefined): object {
  if (comparison === undefined) return {};
  if ("value" in comparison) {
    return { compare: { [SLOP_COMPARISONS[comparison.operator]]: comparison.value } };
  }

  return { compare: { [comparison.operator]: { min: comparison.min, max: comparison.max } } };
}

/** `null` takes any value. */
function slop_condition(rule: DataValidationRule): object | null {
  const condition: DataValidationCondition = rule.condition;
  switch (condition.kind) {
    case "any":
      return null;
    case "list":
      return {
        list: {
          items:
            "source" in condition ? { source: condition.source } : { values: condition.values },
          hideArrow: rule.inCellDropdown === false,
          allowOthers: condition.allowCustom === true,
        },
      };
    case "number": {
      const compared = slop_compared(condition.comparison);
      return condition.integer ? { wholeNumber: compared } : { decimal: compared };
    }
    case "date":
    case "time":
    case "textLength":
      return { [condition.kind]: slop_compared(condition.comparison) };
    case "custom":
      return { formula: condition.formula };
    case "checkbox":
      return { checkbox: { checked: condition.checkedValue, unchecked: condition.uncheckedValue } };
  }
}

interface SlopRule {
  areas: string[];
  condition: object | null;
  refuseBlank: boolean;
  alert: object;
  prompt: object | null;
}

/** A rule as the workbook holds it, without its id. A field that is `null` has its default. */
export function slopValidationRule(rule: DataValidationRule): SlopRule {
  const { start, end } = normalizedRange(rule.range);
  const { helpText, errorTitle, inputTitle, inputMessage } = rule;
  const is_off = rule.policy === "allow";
  const style = rule.errorStyle ?? (rule.policy === "warn" ? "warning" : "stop");
  const has_prompt = inputTitle !== undefined || inputMessage !== undefined;

  return {
    areas: [mergeArea({ r0: start.row, c0: start.col, r1: end.row, c1: end.col })],
    condition: slop_condition(rule),
    refuseBlank: rule.allowBlank === false,
    alert: { style, off: is_off, title: errorTitle, message: helpText },
    prompt: has_prompt
      ? { off: rule.showInputMessage === false, title: inputTitle, message: inputMessage }
      : null,
  };
}
