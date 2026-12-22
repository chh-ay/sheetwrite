import { cellErrorCode } from "./cell-error.js";
import { CellTexts } from "./cell-texts.js";
import { parseDateInput } from "./date-serial.js";
import { numberFormatDateKind } from "./number-format-kind.js";
import { numberLocale } from "./number-locales.js";
import {
  ENTRY_BOOLEAN,
  ENTRY_NUMBER,
  ENTRY_TEXT,
  formatNumber,
  TypedTexts,
} from "./number-texts.js";
import type { CellFormat, CellScalar, CellValue, Column } from "./types/cell.js";

/**
 * Spreadsheet display text for a calculated value.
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
 * whatever the cell's format. Other numbers open as stored, with the decimal
 * sign of `locale` (`1,5` in de-DE); in a `date`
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
  if (shown !== null && reads_back(shown, value, type, locale)) return shown;
  if (type !== "date") return stored_number_text(value, locale);

  for (const code of DATE_EDIT_CODES) {
    const text = formatNumber(value, code);
    if (reads_back(text, value, type, locale)) return text;
  }

  return stored_number_text(value, locale);
}

/** `value` with the 15 significant digits that Excel shows and reads. */
function in_15_digits(value: number): number {
  return Number(value.toPrecision(15));
}

/** A number as Excel's formula bar shows it: 15 digits, in the decimal sign of `locale`. */
function stored_number_text(value: number, locale: string | undefined): string {
  return String(in_15_digits(value)).replace(".", numberLocale(locale).decimal);
}

/** Whether `text`, typed into the cell, is `value` as far as a text can tell. */
function reads_back(
  text: string,
  value: number,
  type: CellFormat,
  locale: string | undefined,
): boolean {
  const read = parseTypedNumber(text, type, locale);
  return read !== null && in_15_digits(read) === in_15_digits(value);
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
  if (text === null) return stored_number_text(value, locale);
  return reads_back(text, value, "general", locale) ? text : stored_number_text(value, locale);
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

/**
 * The text Excel's formula bar shows for a number in a date, time or percent
 * format (`1/15/2026`, `9:30:00 PM`, `12%`), or null for any other format,
 * where it shows the number as stored. A date is in the short date of
 * `locale` with a four-digit year (`15.01.2026` in de-DE), a time in its long
 * time (`09:30:00` in de-DE), whatever the cell's format, a date with a time
 * has two spaces between them (`1/15/2026  9:30:00 AM`), as has a whole date
 * where the locale shows its time (`15.01.2026  00:00:00` in de-DE), and a percentage
 * has its decimal separator. A date Excel cannot show (before 1900 or past
 * 9999) is null too: the formula bar shows the number as stored. US English
 * when unset.
 */
export function formulaBarText(
  value: number,
  numberFormat: string | undefined,
  locale?: string,
): string | null {
  const kind = date_kind_of(numberFormat);
  const shown = numberLocale(locale);
  if (kind === null) {
    if (!numberFormat?.endsWith("%")) return null;
    const percent = percent_text(value * 100);
    return `${shown.decimal === "." ? percent : percent.replace(".", shown.decimal)}%`;
  }
  const code =
    kind === "time" && value < 1
      ? shown.longTime
      : Number.isInteger(value) && !shown.wholeDateShowsTime
        ? shown.shortDate
        : `${shown.shortDate}  ${shown.longTime}`;
  const text = formatNumber(value, code, locale);
  // A date Excel cannot show fills its cell with `#`.
  return text === "#" ? null : text;
}

/** A typed entry: what the cell stores, and the number format Excel gives it. */
export interface ParsedEntry {
  readonly value: CellValue;
  /** The format that shows the entry as typed (`0%` for `12%`); absent when none. */
  readonly numberFormat?: string;
}

/**
 * Reads the text a user typed into a cell, as Excel does.
 *
 * - Blank text clears the cell to `null`.
 * - A cell in the Text format (`@`) keeps the text as typed, `=A1` and `TRUE` too.
 * - Text longer than `=` that starts with it is a formula.
 * - `TRUE`, `FALSE` and error values such as `#N/A` are read in any letter case.
 * - In a `general` column, numbers, percentages, amounts, fractions, dates and
 *   times become numbers, with the format that shows them as typed: `12%` is
 *   0.12 in `0%`. A leading apostrophe keeps the rest as text.
 * - A `number`, `currency` or `date` column reads the same numbers and keeps its
 *   own format.
 * - Anything else is text, as typed.
 *
 * The engine reads the text, so call `await initSheetwrite()` once before.
 *
 * @param raw - The text the user typed.
 * @param type - The column's type.
 * @param numberFormat - The cell's number format, or the column's when it has none.
 * @param locale - The column's `numberLocale`, whose separators and date order apply.
 */
export function parseCellEntry(
  raw: string,
  type: CellFormat,
  numberFormat?: string,
  locale?: string,
): ParsedEntry {
  const plain = entry_without_reading(raw, type, numberFormat);
  if (plain !== null) return plain;

  // Excel keeps ` TRUE ` as text. A column with a type of its own is lenient.
  const text = type === "general" ? raw : raw.trim();
  return read_entry(raw, type, new TypedTexts(CellTexts.from([text]), locale), 0);
}

/** The parts of a column that say how its texts read. */
export type EntryColumn = Pick<Column, "type" | "numberLocale">;

/** The entries of a pasted block, whose texts one engine call reads for each locale. */
export class PastedEntries {
  private readonly by_locale = new Map<string | undefined, TypedTexts>();
  private typed: TypedTexts | undefined;
  private typed_locale: string | undefined;

  constructor(private readonly texts: CellTexts) {}

  /** The block as typed in `locale`; most blocks land in columns of one. */
  private typed_in(locale: string | undefined): TypedTexts {
    if (this.typed !== undefined && this.typed_locale === locale) return this.typed;

    let typed = this.by_locale.get(locale);
    if (typed === undefined) {
      typed = new TypedTexts(this.texts, locale);
      this.by_locale.set(locale, typed);
    }

    this.typed = typed;
    this.typed_locale = locale;
    return typed;
  }

  /** What the text at `index` makes in `column`, as {@link parseCellEntry}. */
  at(index: number, { type, numberLocale: locale }: EntryColumn): ParsedEntry {
    const typed = this.typed_in(locale);
    const kind = typed.kindAt(index);
    // A number is one in every column but a text one, so its text isn't needed.
    if (type !== "text" && kind === ENTRY_NUMBER) return number_entry(type, typed, index);

    const raw = this.texts.at(index);
    // A text that starts with a letter is no blank, formula, error or `'text`.
    if (type === "general" && kind === ENTRY_TEXT && is_letter(this.texts.firstUnitAt(index))) {
      return literal(raw);
    }

    // The block was read with the spaces that a column with a type ignores.
    if (type !== "general" && raw !== raw.trim()) {
      return parseCellEntry(raw, type, undefined, locale);
    }

    return entry_without_reading(raw, type) ?? read_entry(raw, type, typed, index);
  }
}

/**
 * Whether a UTF-16 unit is an ASCII letter or lies between the blocks that
 * have spaces, as nearly every letter of other scripts does.
 */
function is_letter(unit: number): boolean {
  const lower = unit | 0x20;
  return (
    (lower >= 0x61 && lower <= 0x7a) ||
    (unit >= 0xc0 && unit < 0x1680) ||
    (unit > 0x3000 && unit < 0xfeff)
  );
}

function number_entry(type: CellFormat, typed: TypedTexts, index: number): ParsedEntry {
  const value = typed.numberAt(index);
  const number_format = type === "general" ? typed.formatAt(index) : "";
  return number_format === ""
    ? literal(value)
    : { value: { kind: "literal", value }, numberFormat: number_format };
}

/** The entries that need no engine; null for any other text. */
function entry_without_reading(
  raw: string,
  type: CellFormat,
  number_format?: string,
): ParsedEntry | null {
  const trimmed = raw.trim();
  if (trimmed === "") return literal(null);
  if (number_format === "@") return literal(raw);
  if (type === "general" && trimmed.startsWith("'")) return literal(trimmed.slice(1));
  return trimmed.length > 1 && trimmed.startsWith("=")
    ? { value: { kind: "formula", src: trimmed } }
    : null;
}

/** The entry that `raw` makes, which is the text at `index` of `typed`. */
function read_entry(raw: string, type: CellFormat, typed: TypedTexts, index: number): ParsedEntry {
  const kind = typed.kindAt(index);
  if (kind === ENTRY_BOOLEAN) return literal(typed.numberAt(index) === 1);

  if (kind === ENTRY_NUMBER && type !== "text") return number_entry(type, typed, index);

  // The engine doesn't take `#GETTING_DATA` for an error that is typed.
  const trimmed = raw.trim();
  const error = cellErrorCode(trimmed);
  return error === null ? literal(raw) : { value: { kind: "error", error } };
}

function literal(value: CellScalar): ParsedEntry {
  return { value: { kind: "literal", value } };
}

/** The number a typed text is, or `null` for any other entry. */
export function parseTypedNumber(text: string, type: CellFormat, locale?: string): number | null {
  const { value } = parseCellEntry(text, type, undefined, locale);
  return value.kind === "literal" && typeof value.value === "number" ? value.value : null;
}

/** Spreadsheet booleans; ASCII-only, matching the interactive input rule. */
const BOOLEAN_TEXT = /^(TRUE|FALSE)$/i;
const EQUALS_CODE_UNIT = 0x3d;

/**
 * Parse imported text as a literal using the same boolean, number, date, and
 * currency rules as {@link parseCellEntry}. Unlike interactive entry, a leading
 * `=` remains inert text. Declared date columns also accept an existing finite
 * date serial so delimited export/import preserves numeric dates.
 *
 * @param raw - One field of imported text.
 * @param type - The column's format, which decides how dates and currency are read.
 */
export function parseCellLiteralInput(raw: string, type: CellFormat): CellScalar {
  // Imports call this once per field, so the rules are applied directly here
  // instead of building a `CellValue` through `parseCellEntry` and trimming twice.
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
    const amount = parseAmount(trimmed);
    if (amount !== null) return amount;
  }
  return raw;
}

/**
 * An amount with any currency sign, spaces and grouping, or in parentheses
 * for a negative, as US English writes it.
 */
export function parseAmount(raw: string): number | null {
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
