import type { DataValidationCondition, DataValidationOperand } from "@sheetwrite/core";

/** The longest list that Excel takes as text, with its two quotes. */
const LIST_LENGTH_MAX = 255;

/** A validation condition as `<dataValidation>` has it. */
export interface ConditionInFile {
  readonly type: string;
  readonly operator?: string;
  readonly formulas: readonly string[];
}

/** XLSX keeps a validation formula without its leading `=`. */
function operand_text(operand: DataValidationOperand): string {
  return typeof operand === "number" ? String(operand) : operand.slice(1);
}

/** What a file says for `condition`, or nothing when XLSX has no way to say it. */
export function conditionInFile(condition: DataValidationCondition): ConditionInFile | undefined {
  if (condition.kind === "any") return { type: "none", formulas: [] };
  if (condition.kind === "custom") {
    return { type: "custom", formulas: [operand_text(condition.formula)] };
  }
  if (condition.kind === "list" && "source" in condition) {
    return { type: "list", formulas: [operand_text(condition.source)] };
  }

  if (condition.kind === "list" || condition.kind === "checkbox") {
    const values =
      condition.kind === "list"
        ? condition.values
        : [condition.checkedValue ?? true, condition.uncheckedValue ?? false];
    const texts = values.map((value) =>
      value === null ? "" : typeof value === "boolean" ? (value ? "TRUE" : "FALSE") : String(value),
    );
    if (texts.some((text) => /[,\r\n]/.test(text))) return undefined;

    const list = `"${texts.join(",").replaceAll('"', '""')}"`;
    return Array.from(list).length > LIST_LENGTH_MAX
      ? undefined
      : { type: "list", formulas: [list] };
  }

  const { comparison } = condition;
  if (!comparison) return undefined;
  const operands = "value" in comparison ? [comparison.value] : [comparison.min, comparison.max];
  const type =
    condition.kind === "number" ? (condition.integer ? "whole" : "decimal") : condition.kind;
  return { type, operator: comparison.operator, formulas: operands.map(operand_text) };
}
