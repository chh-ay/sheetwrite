import { cellErrorCode } from "./cell-error.js";
import { CellTexts } from "./cell-texts.js";
import { isPercentCode, numberFormatDateKind } from "./number-format-kind.js";
import { numberLocale } from "./number-locales.js";
import {
  ENTRY_BOOLEAN,
  ENTRY_NUMBER,
  ENTRY_TEXT,
  formatNumber,
  TypedTexts,
} from "./number-texts.js";
import type { CellScalar, CellValue, Column } from "./types/cell.js";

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
 * The text a cell paints: numbers and texts through the cell's effective number
 * format (cell style, then column), everything else as {@link cellScalarToText}.
 * Measuring code uses this so widths match what the canvas draws.
 */
export function cellDisplayText(value: CellScalar, numberFormat?: string, locale?: string): string {
  const formatted =
    typeof value === "number" || (typeof value === "string" && cellErrorCode(value) === null);
  return formatted ? formatNumber(value, numberFormat, locale) : cellScalarToText(value);
}

/**
 * The text the cell editor and the formula bar open with for a resolved
 * scalar, as Excel's formula bar shows it. A number in a date, time or
 * percent format opens as `1/15/2026`, `1/15/2026 9:30:00 AM`, `9:30:00 PM`
 * or `12%` ({@link formulaBarText}) when that text reads back as the same
 * number. A time is on the clock of `locale` (US English when unset) whatever
 * the cell's format. Other numbers open as stored, with the decimal sign of
 * `locale` (`1,5` in de-DE).
 *
 * Text that would read back as something else opens with Excel's leading
 * apostrophe (`'007`), which a cell in the Text format (`@`) doesn't need.
 */
export function cellEditText(value: CellScalar, numberFormat?: string, locale?: string): string {
  if (typeof value === "string") {
    const reread = parseCellEntry(value, numberFormat, locale).value;
    return reread.kind === "literal" && reread.value === value ? value : `'${value}`;
  }
  if (typeof value !== "number") return cellScalarToText(value);

  const text = formulaBarText(value, numberFormat, locale);
  return text !== null && reads_back(text, value, locale)
    ? text
    : stored_number_text(value, locale);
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
function reads_back(text: string, value: number, locale: string | undefined): boolean {
  const read = parseTypedNumber(text, locale);
  return read !== null && in_15_digits(read) === in_15_digits(value);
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
    if (!isPercentCode(numberFormat)) return null;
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
 * - Numbers, percentages, amounts, fractions, dates and times become numbers,
 *   with the format that shows them as typed: `12%` is 0.12 in `0%`. A cell
 *   takes that format only while its own is General.
 * - A leading apostrophe keeps the rest as text.
 * - Anything else is text, as typed.
 *
 * The engine reads the text, so call `await initSheetwrite()` once before.
 *
 * @param raw - The text the user typed.
 * @param numberFormat - The cell's number format, or the column's when it has none.
 * @param locale - The column's `numberLocale`, whose separators and date order apply.
 */
export function parseCellEntry(raw: string, numberFormat?: string, locale?: string): ParsedEntry {
  return (
    entry_without_reading(raw, numberFormat) ??
    read_entry(raw, new TypedTexts(CellTexts.from([raw]), locale, numberFormat), 0)
  );
}

/** The parts of a column that say how its texts read. */
export type EntryColumn = Pick<Column, "numberLocale">;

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
  at(index: number, { numberLocale: locale }: EntryColumn, number_format?: string): ParsedEntry {
    if (number_format === "@") return text_entry(this.texts.at(index));

    const typed = this.typed_in(locale);
    const kind = typed.kindAt(index);
    if (kind === ENTRY_NUMBER) return number_entry(typed, index);

    const raw = this.texts.at(index);
    // A text that starts with a letter is no blank, formula, error or `'text`.
    if (kind === ENTRY_TEXT && is_letter(this.texts.firstUnitAt(index))) return literal(raw);

    return entry_without_reading(raw) ?? read_entry(raw, typed, index);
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

function number_entry(typed: TypedTexts, index: number): ParsedEntry {
  const value = typed.numberAt(index);
  const number_format = typed.formatAt(index);
  return number_format === ""
    ? literal(value)
    : { value: { kind: "literal", value }, numberFormat: number_format };
}

/** What `raw` makes in a cell in the Text format. */
function text_entry(raw: string): ParsedEntry {
  return literal(raw.trim() === "" ? null : raw);
}

/** The entries that need no engine; null for any other text. */
function entry_without_reading(raw: string, number_format?: string): ParsedEntry | null {
  if (number_format === "@") return text_entry(raw);
  const trimmed = raw.trim();
  if (trimmed === "") return literal(null);
  if (raw.startsWith("'")) return literal(trimmed.slice(1));
  return trimmed.length > 1 && trimmed.startsWith("=")
    ? { value: { kind: "formula", src: trimmed } }
    : null;
}

/** The entry that `raw` makes, which is the text at `index` of `typed`. */
function read_entry(raw: string, typed: TypedTexts, index: number): ParsedEntry {
  const kind = typed.kindAt(index);
  if (kind === ENTRY_BOOLEAN) return literal(typed.numberAt(index) === 1);

  if (kind === ENTRY_NUMBER) return number_entry(typed, index);

  // The engine doesn't take `#GETTING_DATA` for an error that is typed.
  const trimmed = raw.trim();
  const error = cellErrorCode(trimmed);
  return error === null ? literal(raw) : { value: { kind: "error", error } };
}

function literal(value: CellScalar): ParsedEntry {
  return { value: { kind: "literal", value } };
}

/** The number a typed text is, or `null` for any other entry. */
export function parseTypedNumber(text: string, locale?: string): number | null {
  const { value } = parseCellEntry(text, undefined, locale);
  return value.kind === "literal" && typeof value.value === "number" ? value.value : null;
}
