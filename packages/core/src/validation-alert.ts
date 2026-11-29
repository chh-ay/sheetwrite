/**
 * Excel's data-validation error alert: Stop, Warning or Information, with the
 * rule's title and message or Excel's default text. It loads with the dialog
 * shell the first time a typed value fails a rule.
 */

import { type DialogHost, openDialog } from "./dialog.js";
import { isGeneralCode } from "./general-format.js";
import { formatNumber } from "./number-format.js";
import type {
  DataValidationComparison,
  DataValidationCondition,
  DataValidationOperand,
  DataValidationRule,
} from "./types/document.js";
import {
  DEFAULT_VALIDATION_ERROR,
  DEFAULT_VALIDATION_TITLE,
  validationErrorStyle,
} from "./validation-rule.js";

/** How the cell shows numbers: its number format and its column's locale. */
export interface ValidationCellFormat {
  readonly numberFormat?: string;
  readonly locale?: string;
}

/** The formats a date or time bound shows in when the cell's own format is General. */
const DATE_CODE = "m/d/yyyy";
const TIME_CODE = "h:mm AM/PM";

/** Each operator as words before its bound, as Data Validation's Data box names them. */
const OPERATOR_WORDS: Readonly<Record<DataValidationComparison["operator"], string>> = {
  between: "between",
  notBetween: "not between",
  equal: "equal to",
  notEqual: "not equal to",
  greaterThan: "greater than",
  lessThan: "less than",
  greaterThanOrEqual: "greater than or equal to",
  lessThanOrEqual: "less than or equal to",
};

/** A condition's bounds as one comparison; rules from older files keep a bare min and max. */
function comparison_of(
  min: DataValidationOperand | undefined,
  max: DataValidationOperand | undefined,
  comparison: DataValidationComparison | undefined,
): DataValidationComparison | null {
  if (comparison) return comparison;
  if (min !== undefined && max !== undefined) return { operator: "between", min, max };
  if (min !== undefined) return { operator: "greaterThanOrEqual", value: min };
  if (max !== undefined) return { operator: "lessThanOrEqual", value: max };
  return null;
}

/**
 * What `condition` allows, in words: "Allowed: a whole number between 1 and
 * 5,000." A decimal, date or time bound shows as the cell shows it; a whole
 * number or a text length shows as a whole number with the locale's grouping,
 * never in a cell format with decimals such as currency. Null for a rule a
 * sentence cannot state, such as a custom formula.
 */
function rule_text(
  condition: DataValidationCondition,
  format: ValidationCellFormat,
): string | null {
  const { numberFormat: code, locale } = format;
  let whole = false;
  const shown = (operand: DataValidationOperand, fallback: string | null): string => {
    if (typeof operand === "string") return operand;
    if (whole) return operand.toLocaleString(locale, { maximumFractionDigits: 0 });
    if (!isGeneralCode(code)) return formatNumber(operand, code, locale);
    return fallback === null ? operand.toLocaleString(locale) : formatNumber(operand, fallback);
  };
  let noun: string;
  let fallback: string | null = null;
  switch (condition.kind) {
    case "number":
      noun = condition.integer ? "a whole number" : "a number";
      whole = condition.integer === true;
      break;
    case "date":
      noun = "a date";
      fallback = DATE_CODE;
      break;
    case "time":
      noun = "a time";
      fallback = TIME_CODE;
      break;
    case "textLength":
      noun = "text whose length is";
      whole = true;
      break;
    case "list":
      return "values" in condition
        ? `Allowed: one of ${condition.values.map(String).join(", ")}.`
        : "Allowed: a value from the list.";
    default:
      return null;
  }
  const comparison = comparison_of(condition.min, condition.max, condition.comparison);
  if (comparison === null) return null;
  const bounds =
    "value" in comparison
      ? shown(comparison.value, fallback)
      : `${shown(comparison.min, fallback)} and ${shown(comparison.max, fallback)}`;
  return `Allowed: ${noun} ${OPERATOR_WORDS[comparison.operator]} ${bounds}.`;
}

/**
 * The button the user chose. `retry` (Stop) and `no` (Warning) return to the
 * entry; `yes` (Warning) and `ok` (Information) keep the value; `cancel`
 * (every style, Escape too) drops the entry.
 */
export type ValidationAlertAnswer = "retry" | "yes" | "no" | "ok" | "cancel";

/** The glyph each style shows beside its message, as Excel's alert icons. */
const STYLE_GLYPHS = { stop: "\u00d7", warning: "!", information: "i" } as const;

const STYLE_BUTTONS = {
  stop: [
    { label: "Retry", value: "retry", default: true },
    { label: "Cancel", value: "cancel" },
  ],
  // No is the default, as in Excel, so a quick Enter does not keep the value.
  warning: [
    { label: "Yes", value: "yes" },
    { label: "No", value: "no", default: true },
    { label: "Cancel", value: "cancel" },
  ],
  information: [
    { label: "OK", value: "ok", default: true },
    { label: "Cancel", value: "cancel" },
  ],
} as const;

/** Each button value as its answer; Escape and close give `cancel`. */
const ANSWERS: Readonly<Record<string, ValidationAlertAnswer>> = {
  retry: "retry",
  yes: "yes",
  no: "no",
  ok: "ok",
  cancel: "cancel",
};

let alert_count = 0;

/**
 * Show the error alert of `rule` over the grid behind `grid`. Without the
 * rule's own message it shows Excel's default, then what the rule allows,
 * its bounds as the cell's `format` shows numbers.
 */
export function validationAlert(
  grid: DialogHost,
  rule: DataValidationRule,
  format: ValidationCellFormat = {},
): { readonly result: Promise<ValidationAlertAnswer>; close(): void } {
  const style = validationErrorStyle(rule);
  const body = document.createElement("div");
  body.className = "sheetwrite-validation-alert";
  const icon = document.createElement("span");
  icon.className = "sheetwrite-validation-alert-icon";
  icon.dataset.style = style;
  icon.setAttribute("aria-hidden", "true");
  icon.textContent = STYLE_GLYPHS[style];
  const message = document.createElement("p");
  message.className = "sheetwrite-dialog-message";
  message.textContent = rule.helpText || DEFAULT_VALIDATION_ERROR;
  const text = document.createElement("div");
  text.id = `sheetwrite-validation-alert-${++alert_count}`;
  text.append(message);
  const allowed = rule.helpText ? null : rule_text(rule.condition, format);
  if (allowed !== null) {
    const note = document.createElement("p");
    note.className = "sheetwrite-dialog-note";
    note.textContent = allowed;
    text.append(note);
  }
  if (style === "warning") {
    const question = document.createElement("p");
    question.className = "sheetwrite-dialog-message";
    question.textContent = "Continue?";
    text.append(question);
  }
  body.append(icon, text);
  const dialog = openDialog(grid, {
    title: rule.errorTitle || DEFAULT_VALIDATION_TITLE,
    role: "alertdialog",
    body,
    buttons: STYLE_BUTTONS[style],
    cancel: "cancel",
  });
  dialog.element.setAttribute("aria-describedby", text.id);
  return {
    result: dialog.result.then((value) => ANSWERS[value] ?? "cancel"),
    close: () => dialog.close(),
  };
}
