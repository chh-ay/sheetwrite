import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { numberFormatDateKind } from "./number-format-kind.js";
import type { CellFormat, Column } from "./types/cell.js";
import type { CellEditor, DatePickerOptions } from "./types/grid.js";

/**
 * What the date picker edits for a cell: a day (`date`), a day and a time
 * (`datetime`) or only a time of day (`time`), with the cell's column type,
 * number format and locale, which the text it writes into the editor follows.
 */
export interface DateEntry {
  readonly kind: "date" | "datetime" | "time";
  readonly type: CellFormat;
  readonly format: string | undefined;
  readonly locale: string | undefined;
  /** The format shows seconds, so the time row has a seconds field. */
  readonly seconds: boolean;
  /** The format shows `AM/PM` or `A/P`, so the time row has a 12-hour clock. */
  readonly twelveHour: boolean;
  /** `DatePickerOptions.weekNumbers`. */
  readonly weekNumbers?: DatePickerOptions["weekNumbers"];
}

/** A date cell's editing: the built-in picker's entry, or the host's replacement editor. */
export interface DatePickerChoice {
  readonly entry: DateEntry | undefined;
  readonly editor: CellEditor | undefined;
}

/** The format's visible parts: no quoted text, no `[...]` sections, no escaped characters. */
function visible_code(format: string): string {
  return format.replace(/"[^"]*"|\[[^\]]*\]|\\./g, "");
}

/**
 * The date picker's entry for a cell of `type` shown in `format`: a format
 * that shows a date or a time, or a `date` column without a format, which
 * shows `m/d/yyyy`. A text column stores what is typed, so it has none.
 */
function date_entry_of(
  type: CellFormat,
  format: string | undefined,
  locale: string | undefined,
): DateEntry | null {
  if (type === "text") return null;
  const kind = numberFormatDateKind(format);
  if (kind === null && !(type === "date" && format === undefined)) return null;

  const visible = format === undefined ? "" : visible_code(format);
  const has_time = /[hs]/i.test(visible) || (format !== undefined && /\[[hms]+\]/i.test(format));
  return {
    kind: kind === "time" ? "time" : has_time ? "datetime" : "date",
    type,
    format,
    locale,
    seconds: /s/i.test(visible) || (format !== undefined && /\[s+\]/i.test(format)),
    twelveHour: /AM\/PM|A\/P/i.test(visible),
  };
}

/**
 * Reject a way to count weeks that the picker does not know, such as `"ISO"`,
 * which would otherwise show wrong numbers without a word.
 */
export function assertDatePicker(
  option: boolean | DatePickerOptions | CellEditor | undefined,
): void {
  if (typeof option !== "object" || "mount" in option) return;

  const { weekNumbers: week_numbers } = option;
  if (week_numbers === undefined || week_numbers === "iso" || week_numbers === "locale") return;

  throw new SheetwriteError(
    "invalid-argument",
    "create-grid",
    errorMessage("date-picker-week-numbers-invalid", 'datePicker.weekNumbers is "iso" or "locale"'),
  );
}

/**
 * How an edit of a date or time cell opens, by `GridOptions.datePicker`
 * (`option`): with the built-in picker (`true` or its settings), with the
 * host's editor in its place, or as a plain text edit (`false`). A formula, a list or
 * checkbox rule and a column's own editor keep their edit, so they get none.
 */
export function datePickerChoice(
  option: boolean | DatePickerOptions | CellEditor,
  column: Column,
  format: string | undefined,
  plain: boolean,
): DatePickerChoice | null {
  if (option === false || !plain || column.editor !== undefined) return null;
  const entry = date_entry_of(column.type, format, column.numberLocale);
  if (entry === null) return null;
  if (option === true) return { entry, editor: undefined };
  if ("mount" in option) return { entry: undefined, editor: option };
  return { entry: { ...entry, weekNumbers: option.weekNumbers }, editor: undefined };
}
