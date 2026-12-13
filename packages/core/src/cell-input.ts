import { cellErrorCode } from "./cell-error.js";
import { parseDateInput } from "./date-serial.js";
import { mayBeGeneralNumber, parseGeneralNumber, shortDateOf } from "./general-entry.js";
import { numberFormatDateKind } from "./number-format-kind.js";
import { formatNumber } from "./number-format.js";
import type { CellFormat, CellScalar, CellValue } from "./types/cell.js";

/**
 * Spreadsheet display text for a resolved scalar.
 *
 * @returns `""` for an empty cell, `TRUE` or `FALSE` for a boolean, and the
 *   unformatted text of anything else.
 */
export function cellScalarToText(value: CellScalar): string {
  if (value === null) return "";
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  return String(value);
}

/**
 * The text a cell paints: numbers through the cell's effective number format
 * (cell style, then column), everything else as {@link cellScalarToText}.
 * Measuring code uses this so widths match what the canvas draws.
 */
export function cellDisplayText(value: CellScalar, numberFormat?: string, locale?: string): string {
  return typeof value === "number"
    ? formatNumber(value, numberFormat, locale)
    : cellScalarToText(value);
}

/** Date codes tried for a date cell's edit text, finest last. */
const DATE_EDIT_CODES = ["yyyy-mm-dd", "yyyy-mm-dd hh:mm", "yyyy-mm-dd hh:mm:ss"] as const;

/**
 * The text the cell editor and the formula bar open with for a resolved
 * scalar, as Excel's formula bar shows it. A number in a date, time or
 * percent format opens as `1/15/2026`, `1/15/2026 9:30:00 AM`, `9:30:00 PM`
 * or `12%` ({@link formulaBarText}), in any column but a text one, when that
 * text reads back as the same number; a `date` column without a format counts
 * as a date one. A time is on the clock of `locale` (US English when unset)
 * whatever the cell's format. Other numbers open as stored; in a `date`
 * column a serial no such text reproduces opens as the first `yyyy-mm-dd`,
 * `yyyy-mm-dd hh:mm` or `yyyy-mm-dd hh:mm:ss` text that reads back exactly.
 *
 * In a `general` column, text that would read back as a number opens with
 * Excel's leading apostrophe (`'007`).
 */
export function cellEditText(
  value: CellScalar,
  type: CellFormat,
  numberFormat?: string,
  locale?: string,
): string {
  if (type === "general") return general_edit_text(value, numberFormat, locale);
  if (type === "text" || typeof value !== "number") return cellScalarToText(value);

  const shown = formulaBarText(
    value,
    numberFormat ?? (type === "date" ? "m/d/yyyy" : undefined),
    locale,
  );
  if (shown !== null) {
    const reread = parseCellInput(shown, type, numberFormat, locale);
    if (reread.kind === "literal" && reread.value === value) return shown;
  }
  if (type !== "date") return cellScalarToText(value);

  for (const code of DATE_EDIT_CODES) {
    const text = formatNumber(value, code);
    if (parseDateInput(text) === value) return text;
  }

  return cellScalarToText(value);
}

/** {@link cellEditText} in a `general` column: text that reads back as the same value. */
function general_edit_text(
  value: CellScalar,
  number_format: string | undefined,
  locale: string | undefined,
): string {
  if (typeof value === "string") {
    const reread = parseCellEntry(value, "general", undefined, locale).value;
    return reread.kind === "literal" && reread.value === value ? value : `'${value}`;
  }
  if (typeof value !== "number") return cellScalarToText(value);
  const text = formulaBarText(value, number_format, locale);
  if (text === null) return cellScalarToText(value);
  const reread = parseCellEntry(text, "general", undefined, locale).value;
  return reread.kind === "literal" && reread.value === value ? text : cellScalarToText(value);
}

/** Each format code's date kind; a workbook uses few codes, and Find asks once per cell. */
const DATE_KIND_LIMIT = 256;
const date_kinds = new Map<string, "date" | "time" | null>();

function date_kind_of(format: string | undefined): "date" | "time" | null {
  if (format === undefined) return null;
  let kind = date_kinds.get(format);
  if (kind === undefined) {
    kind = numberFormatDateKind(format);
    if (date_kinds.size >= DATE_KIND_LIMIT) date_kinds.clear();
    date_kinds.set(format, kind);
  }
  return kind;
}

/** Most characters a plain shortest number text of at most 15 significant digits has. */
const PLAIN_15_DIGITS_LENGTH = 15;

/**
 * `percent` rounded to Excel's 15 significant digits, as the shortest text:
 * `Number(percent.toPrecision(15))` printed. A shortest text of at most 15
 * digits is that already: it lies within half a unit in the last place of
 * the binary value, far closer than any other 15-digit decimal, so rounding
 * to 15 digits gives it back. Find writes this per cell, and the shortest
 * text is several times cheaper than `toPrecision`.
 */
function percent_text(percent: number): string {
  const shortest = String(percent);
  if (shortest.length <= PLAIN_15_DIGITS_LENGTH && !shortest.includes("e")) return shortest;
  return String(Number(percent.toPrecision(15)));
}

/** Whether each locale writes a time on the 12-hour clock; a workbook uses few locales. */
const twelve_hour_locales = new Map<string, boolean>();

/**
 * Whether `locale` writes a time on the 12-hour clock, as `Intl` resolves its
 * hour cycle: `en-US` does, `de-DE` and `en-GB` do not. US English when unset.
 */
function twelve_hour_clock(locale: string | undefined): boolean {
  if (locale === undefined || locale === "en-US") return true;
  let twelve = twelve_hour_locales.get(locale);
  if (twelve === undefined) {
    const cycle = new Intl.DateTimeFormat(locale, { hour: "numeric" }).resolvedOptions().hourCycle;
    twelve = cycle === "h11" || cycle === "h12";
    twelve_hour_locales.set(locale, twelve);
  }
  return twelve;
}

/**
 * The text Excel's formula bar shows for a number in a date, time or percent
 * format (`1/15/2026`, `9:30:00 PM`, `12%`), or null for any other format,
 * where it shows the number as stored. A date is in the short date of
 * `locale` with a four-digit year (`15.01.2026` in de-DE), and a time is on
 * its clock, whatever the cell's format. US English when unset.
 */
export function formulaBarText(
  value: number,
  numberFormat: string | undefined,
  locale?: string,
): string | null {
  const kind = date_kind_of(numberFormat);
  if (kind === null) return numberFormat?.endsWith("%") ? `${percent_text(value * 100)}%` : null;
  const time = twelve_hour_clock(locale) ? "h:mm:ss AM/PM" : "h:mm:ss";
  if (kind === "date" || (kind === "time" && value >= 1)) {
    const date = shortDateOf(locale).code;
    return formatNumber(value, Number.isInteger(value) ? date : `${date} ${time}`);
  }
  return formatNumber(value, time);
}

/**
 * Coerce raw text input into a {@link CellValue}, following spreadsheet
 * input-bar conventions:
 *
 * - blank (after trimming) clears the cell to a `null` literal;
 * - in a cell formatted as Text (`@`), anything else stays text exactly as
 *   typed, as in Excel: numbers, dates, `TRUE` and formulas alike;
 * - in a `general` column, the entry reads as Excel's General format reads it:
 *   numbers, percentages, amounts, dates and times, and `'` keeps text;
 * - text longer than one character beginning with `=` becomes a formula;
 * - one of Excel's error constants (`CELL_ERROR_CODES`), such as `#N/A` in
 *   any letter case, becomes that error value;
 * - in a `number`, `currency` or `date` column a finite numeric string becomes a
 *   number literal (in a `date` column, that number is the date serial);
 * - in a `date` column a recognized date string ({@link parseDateInput}) becomes
 *   its serial-number literal;
 * - in a `currency` column a currency string ({@link parseCurrencyInput}) becomes
 *   a plain number literal;
 * - in a `number`, `currency` or `date` column a percentage, date or time that
 *   Excel reads (`12%`, `1/15/2026`, `1/15/2026 9:30:00 AM`) becomes its number,
 *   so the text the formula bar shows reads back;
 * - anything else is stored verbatim as a text literal (the untrimmed `raw`).
 *
 * Shared by the grid's inline editor and any host-built formula bar, so input
 * parsing is identical everywhere instead of re-derived per consumer.
 *
 * @param raw - The text the user typed.
 * @param type - The column's format, which decides how dates and currency are read.
 * @param numberFormat - The cell's effective number format (cell style, then
 *   column); the Text format `@` keeps the input as text.
 * @param locale - The column's number locale, whose separators a `general`
 *   column reads.
 */
export function parseCellInput(
  raw: string,
  type: CellFormat,
  numberFormat?: string,
  locale?: string,
): CellValue {
  if (type === "general") return parseCellEntry(raw, type, numberFormat, locale).value;
  const trimmed = raw.trim();

  if (trimmed === "") {
    return { kind: "literal", value: null };
  }

  if (numberFormat === "@") {
    return { kind: "literal", value: raw };
  }

  if (trimmed.length > 1 && trimmed.startsWith("=")) {
    return { kind: "formula", src: trimmed };
  }

  if (/^(TRUE|FALSE)$/i.test(trimmed)) {
    return { kind: "literal", value: trimmed.toUpperCase() === "TRUE" };
  }

  const error = cellErrorCode(trimmed);
  if (error !== null) return { kind: "error", error };

  if (type === "number" || type === "currency" || type === "date") {
    const parsed = Number(trimmed);
    if (Number.isFinite(parsed)) {
      return { kind: "literal", value: parsed };
    }
  }

  if (type === "date") {
    const serial = parseDateInput(trimmed);
    if (serial !== null) {
      return { kind: "literal", value: serial };
    }
  }

  if (type === "currency") {
    const amount = parseCurrencyInput(trimmed);
    if (amount !== null) {
      return { kind: "literal", value: amount };
    }
  }

  // A date, time or percentage reads as Excel reads it in any number format.
  if (type === "number" || type === "currency" || type === "date") {
    const entry = parseCellEntry(raw, "general", undefined, locale).value;
    if (entry.kind === "literal" && typeof entry.value === "number") return entry;
  }

  return { kind: "literal", value: raw };
}

/** A typed entry: what the cell stores, and the number format Excel's General gives it. */
export interface ParsedEntry {
  readonly value: CellValue;
  /** The format that shows the entry as typed (`0%` for `12%`); absent when none. */
  readonly numberFormat?: string;
}

/**
 * Read a typed entry as {@link parseCellInput} does, and in a `general`
 * column also the number format Excel's General format gives the cell, as in
 * Excel: `12%` is 0.12 in `0%`, `$4.50` is 4.5 in `$#,##0.00`, `1/15/2026`
 * is its date serial in `m/d/yyyy`, `9:30 PM` a time in `h:mm AM/PM`, `1,234`
 * is 1234 in `#,##0`, `1e5` is 100000 in `0.00E+00` and `1 1/2` is 1.5 in
 * `# ?/?`. `007` is 7. A leading apostrophe keeps the rest as text. `locale`
 * gives the grouping and decimal separators; dates read in US order.
 */
export function parseCellEntry(
  raw: string,
  type: CellFormat,
  numberFormat?: string,
  locale?: string,
): ParsedEntry {
  if (type !== "general") return { value: parseCellInput(raw, type, numberFormat) };
  const trimmed = raw.trim();
  if (trimmed === "") return { value: { kind: "literal", value: null } };
  if (numberFormat === "@") return { value: { kind: "literal", value: raw } };
  if (trimmed.startsWith("'")) return { value: { kind: "literal", value: trimmed.slice(1) } };
  if (trimmed.length > 1 && trimmed.startsWith("=")) {
    return { value: { kind: "formula", src: trimmed } };
  }
  if ((trimmed.length === 4 || trimmed.length === 5) && BOOLEAN_TEXT.test(trimmed)) {
    return { value: { kind: "literal", value: trimmed.toUpperCase() === "TRUE" } };
  }
  const error = cellErrorCode(trimmed);
  if (error !== null) return { value: { kind: "error", error } };
  // Most text cannot be a number, date or time from its first character.
  if (!mayBeGeneralNumber(trimmed)) return { value: { kind: "literal", value: raw } };
  // Plain decimals and percentages, the common numbers, need no other reading
  // where `.` is the decimal point.
  if (locale === undefined || locale === "en-US") {
    const end = trimmed.length;
    const percent = trimmed.charCodeAt(end - 1) === PERCENT_CODE_UNIT;
    const plain = parsePlainDecimal(trimmed, 0, percent ? end - 1 : end, percent ? 2 : 0);
    if (plain !== undefined) {
      const value: CellValue = { kind: "literal", value: plain };
      if (!percent) return { value };
      return { value, numberFormat: trimmed.includes(".") ? "0.00%" : "0%" };
    }
  }
  const number = parseGeneralNumber(trimmed, locale);
  if (number === null) return { value: { kind: "literal", value: raw } };
  const value: CellValue = { kind: "literal", value: number.value };
  return number.numberFormat === undefined
    ? { value }
    : { value, numberFormat: number.numberFormat };
}

/** Spreadsheet booleans; ASCII-only, matching the interactive input rule. */
const BOOLEAN_TEXT = /^(TRUE|FALSE)$/i;
const EQUALS_CODE_UNIT = 0x3d;

/**
 * Parse imported text as a literal using the same boolean, number, date, and
 * currency rules as {@link parseCellInput}. Unlike interactive entry, a leading
 * `=` remains inert text. Declared date columns also accept an existing finite
 * date serial so delimited export/import preserves numeric dates.
 *
 * @param raw - One field of imported text.
 * @param type - The column's format, which decides how dates and currency are read.
 */
export function parseCellLiteralInput(raw: string, type: CellFormat): CellScalar {
  // Imports call this once per field, so the rules are applied directly here
  // instead of building a `CellValue` through `parseCellInput` and trimming twice.
  const trimmed = raw.trim();

  if (trimmed === "") return null;
  // Interactive entry turns this into a formula; imports keep the raw text.
  if (trimmed.length > 1 && trimmed.charCodeAt(0) === EQUALS_CODE_UNIT) return raw;

  if ((trimmed.length === 4 || trimmed.length === 5) && BOOLEAN_TEXT.test(trimmed)) {
    return trimmed.toUpperCase() === "TRUE";
  }
  if (type === "number" || type === "currency" || type === "date") {
    const parsed = Number(trimmed);
    if (Number.isFinite(parsed)) return parsed;
  }
  if (type === "date") {
    const serial = parseDateInput(trimmed);
    if (serial !== null) return serial;
  }
  if (type === "currency") {
    const amount = parseCurrencyInput(trimmed);
    if (amount !== null) return amount;
  }
  return raw;
}

const ZERO_CODE_UNIT = 0x30;
const NINE_CODE_UNIT = 0x39;
const PLUS_CODE_UNIT = 0x2b;
const MINUS_CODE_UNIT = 0x2d;
const DOT_CODE_UNIT = 0x2e;
const PERCENT_CODE_UNIT = 0x25;
/** Significant digits whose integer value is exact in a double (below 2^53). */
const MAX_EXACT_DIGITS = 15;
/** Powers of ten that are exact in a double, as literals so no rounding enters. */
const EXACT_POWERS_OF_TEN: readonly number[] = [
  1, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17,
  1e18, 1e19, 1e20, 1e21, 1e22,
];

/**
 * The number {@link parseCellLiteralInput} reads from `text.slice(start, end)`
 * in a `number`, `currency` or `date` column, without building that string,
 * when the span is a plain decimal: an optional sign, digits with at most one
 * point, nothing else, at most 15 significant digits and 22 decimals.
 * `undefined` for any other span, which then takes the string path.
 * `shift` divides by that power of ten more, so `12.5` with 2 reads 0.125 for
 * `12.5%`.
 *
 * The result equals `Number()`: the digits form an exact integer below 2^53
 * and the power of ten is exact, so one IEEE division rounds correctly.
 */
export function parsePlainDecimal(
  text: string,
  start: number,
  end: number,
  shift = 0,
): number | undefined {
  let index = start;
  const sign = text.charCodeAt(index);
  const negative = sign === MINUS_CODE_UNIT;
  if (negative || sign === PLUS_CODE_UNIT) index += 1;
  let mantissa = 0;
  let significant_digits = 0;
  let decimals = 0;
  let has_digit = false;
  let has_point = false;
  for (; index < end; index += 1) {
    const code = text.charCodeAt(index);
    if (code >= ZERO_CODE_UNIT && code <= NINE_CODE_UNIT) {
      has_digit = true;
      if (has_point) decimals += 1;
      // Leading zeros are not significant.
      if (mantissa === 0 && code === ZERO_CODE_UNIT) continue;
      significant_digits += 1;
      if (significant_digits > MAX_EXACT_DIGITS) return undefined;
      mantissa = mantissa * 10 + (code - ZERO_CODE_UNIT);
    } else if (code === DOT_CODE_UNIT && !has_point) {
      has_point = true;
    } else {
      return undefined;
    }
  }
  const scale = EXACT_POWERS_OF_TEN[decimals + shift];
  if (!has_digit || scale === undefined) return undefined;
  const magnitude = mantissa / scale;
  return negative ? -magnitude : magnitude;
}

/**
 * Parse a currency-formatted string into a plain number, or `null` when the
 * remaining text is not numeric. Strips currency symbols (`$ € £ ¥ ¤`), thousands
 * grouping (`,`), and whitespace, and reads accounting-style parentheses
 * (`(1,234.50)`) as a negative amount. Grouping and decimals follow US English:
 * `,` groups digits and `.` is the decimal point.
 *
 * @param raw - Text such as `$1,234.50` or `(1,234.50)`.
 * @returns The amount, such as `1234.5` or `-1234.5`, or `null`.
 */
export function parseCurrencyInput(raw: string): number | null {
  let body = raw.replace(/[$€£¥¤,\s]/g, "");
  if (body === "") return null;

  let sign = 1;
  if (body.startsWith("(") && body.endsWith(")")) {
    sign = -1;
    body = body.slice(1, -1);
  }
  if (body === "") return null;

  const parsed = Number(body);
  return Number.isFinite(parsed) ? sign * parsed : null;
}
