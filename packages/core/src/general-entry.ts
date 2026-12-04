// Excel's General format reads typed text as a number, date or time and gives
// the cell the number format that shows it as typed: `12%` is 0.12 shown as
// `0%`, `1/15/2026` the date serial shown as `m/d/yyyy`. A `general` column
// (every column Sheetwrite makes itself) reads entries this way; a column a
// host types as `text` keeps the text.
// https://support.microsoft.com/en-us/office/available-number-formats-in-excel-0afe8f52-97db-41f1-b972-4b46e9f1e8d2

import { componentsToSerial, parseDateInput } from "./date-serial.js";

/** A number read from General text, and the format Excel gives the cell, if any. */
export interface GeneralNumber {
  readonly value: number;
  readonly numberFormat?: string;
}

interface Separators {
  readonly group: string;
  readonly decimal: string;
}

const US_SEPARATORS: Separators = { group: ",", decimal: "." };
const separator_cache = new Map<string, Separators>();

/** The grouping and decimal separators of `locale`, as `Intl` formats numbers there. */
function separators_of(locale: string | undefined): Separators {
  if (locale === undefined || locale === "en-US") return US_SEPARATORS;
  let found = separator_cache.get(locale);
  if (found === undefined) {
    const parts = new Intl.NumberFormat(locale).formatToParts(12_345.6);
    found = {
      group: parts.find((part) => part.type === "group")?.value ?? ",",
      decimal: parts.find((part) => part.type === "decimal")?.value ?? ".",
    };
    separator_cache.set(locale, found);
  }
  return found;
}

const CURRENCY_SYMBOLS = "$€£¥";
const MONTHS = [
  "january",
  "february",
  "march",
  "april",
  "may",
  "june",
  "july",
  "august",
  "september",
  "october",
  "november",
  "december",
];

/** Excel's two-digit years: 00 to 29 are 2000s, 30 to 99 are 1900s. */
function full_year(text: string): number {
  const year = Number(text);
  if (text.length > 2) return year;
  return year < 30 ? 2000 + year : 1900 + year;
}

/** The month its English name or first three letters (or `Sept`) give, 1 to 12, or 0. */
function month_of(name: string): number {
  const lower = name.toLowerCase();
  const index = MONTHS.findIndex(
    (month) =>
      lower === month || lower === month.slice(0, 3) || (lower === "sept" && month === "september"),
  );
  return index + 1;
}

const PLAIN_NUMBER = /^(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/;

/**
 * A number in General text: signs, parentheses for a negative, grouping in
 * threes, a decimal part, an exponent, a leading currency symbol or a
 * trailing `%`.
 */
function general_number(text: string, separators: Separators): GeneralNumber | null {
  let body = text;
  let negative = false;
  if (body.startsWith("(") && body.endsWith(")")) {
    negative = true;
    body = body.slice(1, -1).trim();
  }
  let signed = false;
  const take_sign = (): void => {
    if (signed || negative) return;
    if (body.startsWith("-") || body.startsWith("+")) {
      negative = body.startsWith("-");
      signed = true;
      body = body.slice(1).trimStart();
    }
  };
  take_sign();
  let symbol = "";
  if (body.length > 0 && CURRENCY_SYMBOLS.includes(body[0]!)) {
    symbol = body[0]!;
    body = body.slice(1).trimStart();
    take_sign();
  }
  let percent = false;
  if (symbol === "" && body.endsWith("%")) {
    percent = true;
    body = body.slice(0, -1).trimEnd();
  }

  // Grouping is in threes after the first group, as Excel reads it.
  let grouped = false;
  const decimal_at = body.indexOf(separators.decimal);
  const whole = decimal_at < 0 ? body : body.slice(0, decimal_at);
  if (whole.includes(separators.group)) {
    const groups = whole.split(separators.group);
    if (!/^\d{1,3}$/.test(groups[0]!) || groups.slice(1).some((group) => !/^\d{3}$/.test(group))) {
      return null;
    }
    grouped = true;
  }
  const plain =
    (grouped ? whole.split(separators.group).join("") : whole) +
    (decimal_at < 0 ? "" : `.${body.slice(decimal_at + separators.decimal.length)}`);
  const match = PLAIN_NUMBER.exec(plain);
  if (match === null || (match[1] === "" && (match[2] ?? "") === "")) return null;
  const scientific = match[3] !== undefined;
  if (scientific && (grouped || percent || symbol !== "")) return null;
  const decimals = (match[2] ?? "").length > 0;

  let value = Number(plain);
  if (!Number.isFinite(value)) return null;
  if (percent) value = Number((value / 100).toPrecision(15));
  if (negative) value = -value;

  if (scientific) return { value, numberFormat: "0.00E+00" };
  if (percent) return { value, numberFormat: decimals ? "0.00%" : "0%" };
  if (symbol !== "") return { value, numberFormat: `${symbol}#,##0${decimals ? ".00" : ""}` };
  if (grouped) return { value, numberFormat: decimals ? "#,##0.00" : "#,##0" };
  return { value };
}

const TIME = /^(\d{1,2})(?::(\d{2})(?::(\d{2}))?)?\s*(?:([AaPp])[Mm]?)?$/;

/** A time of day as a fraction of a day: `9:30`, `9:30:15`, `9:30 PM`, `9 PM`. */
function general_time(text: string): GeneralNumber | null {
  const match = TIME.exec(text);
  if (match === null) return null;
  const [, hour_text, minute_text, second_text, meridiem] = match;
  // A bare number is not a time; `9 PM` is.
  if (minute_text === undefined && meridiem === undefined) return null;
  let hour = Number(hour_text);
  const minute = Number(minute_text ?? 0);
  const second = Number(second_text ?? 0);
  if (minute > 59 || second > 59) return null;
  if (meridiem !== undefined) {
    if (hour < 1 || hour > 12) return null;
    hour = (hour % 12) + (meridiem.toLowerCase() === "p" ? 12 : 0);
  }
  const value = (hour * 3600 + minute * 60 + second) / 86_400;
  const seconds = second_text !== undefined;
  if (meridiem !== undefined) {
    return { value, numberFormat: seconds ? "h:mm:ss AM/PM" : "h:mm AM/PM" };
  }
  // Excel reads 25:30 as a duration past one day.
  if (hour > 23) return { value, numberFormat: "[h]:mm:ss" };
  return { value, numberFormat: seconds ? "h:mm:ss" : "h:mm" };
}

const DAY_MONTH_YEAR = /^(\d{1,2})[-\s]([A-Za-z]{3,9})(?:[-\s](\d{2}|\d{4}))?$/;
const MONTH_DAY_YEAR = /^([A-Za-z]{3,9})\s(\d{1,2}),?\s(\d{4})$/;
const MONTH_NUMBER = /^([A-Za-z]{3,9})[-\s](\d{1,2}|\d{4})$/;

/**
 * How a locale writes a short date in numbers, as `Intl` formats it: the
 * order of day, month and year, the separator, and the date code with a
 * four-digit year (`m/d/yyyy` in en-US, `dd.mm.yyyy` in de-DE).
 */
export interface ShortDate {
  readonly order: "mdy" | "dmy" | "ymd";
  readonly separator: string;
  readonly code: string;
}

const US_SHORT_DATE: ShortDate = { order: "mdy", separator: "/", code: "m/d/yyyy" };
const short_date_cache = new Map<string, ShortDate>();

/** The short date of `locale`, read once from `Intl` and cached; US English when unset. */
export function shortDateOf(locale: string | undefined): ShortDate {
  if (locale === undefined || locale === "en-US") return US_SHORT_DATE;
  let found = short_date_cache.get(locale);
  if (found === undefined) {
    const parts = new Intl.DateTimeFormat(locale, {
      dateStyle: "short",
      timeZone: "UTC",
    }).formatToParts(Date.UTC(2026, 0, 5));
    let order = "";
    let separator = "";
    let padded = false;
    for (const part of parts) {
      if (part.type === "day" || part.type === "month" || part.type === "year") {
        order += part.type[0];
        if (part.type === "day") padded = part.value.length === 2;
      } else if (part.type === "literal" && separator === "") {
        separator = part.value.trim();
      }
    }
    const known = order === "dmy" || order === "ymd" ? order : "mdy";
    const sign = separator.length === 1 ? separator : "/";
    const day = padded ? "dd" : "d";
    const month = padded ? "mm" : "m";
    found = {
      order: known,
      separator: sign,
      code:
        known === "dmy"
          ? `${day}${sign}${month}${sign}yyyy`
          : known === "ymd"
            ? `yyyy${sign}${month}${sign}${day}`
            : `${month}${sign}${day}${sign}yyyy`,
    };
    short_date_cache.set(locale, found);
  }
  return found;
}

/**
 * The number format of a short date in `locale`, with a four-digit year, as
 * a date typed into a General cell gets it: `m/d/yyyy` in US English, which
 * is also the default, and `dd.mm.yyyy` in de-DE.
 *
 * @param locale - BCP 47 locale, such as a column's `numberLocale`.
 */
export function shortDateFormat(locale?: string): string {
  return shortDateOf(locale).code;
}

/** The date `day` of `month` in the current year, shown as `d-mmm`, or null. */
function day_of_this_year(month: number, day: number): GeneralNumber | null {
  const serial = componentsToSerial(new Date().getFullYear(), month, day, 0, 0, 0);
  return serial === null ? null : { value: serial, numberFormat: "d-mmm" };
}

/** The first day of `month` in the year `year` gives, shown as `mmm-yy`, or null. */
function first_of_month(month: number, year: string): GeneralNumber | null {
  const serial = componentsToSerial(full_year(year), month, 1, 0, 0, 0);
  return serial === null ? null : { value: serial, numberFormat: "mmm-yy" };
}

/**
 * A date of a month and one number, as Excel reads it: day and month of the
 * current year when that day exists, else the first of the month in that
 * year, else text. `Jan-26` is 26 January, `Feb-30` is February 1930 and
 * `1/99` is January 1999.
 * https://learn.microsoft.com/en-us/troubleshoot/microsoft-365-apps/excel/two-digit-year-numbers
 */
function two_part_date(month: number, number: string): GeneralNumber | null {
  return (
    (number.length <= 2 ? day_of_this_year(month, Number(number)) : null) ??
    first_of_month(month, number)
  );
}

/** Whether `part` is one to four digits. */
function is_date_number(part: string): boolean {
  if (part.length === 0 || part.length > 4) return false;
  for (let index = 0; index < part.length; index++) {
    const code = part.charCodeAt(index);
    if (code < 0x30 || code > 0x39) return false;
  }
  return true;
}

/**
 * A date of two or three numbers split by `/` or the locale's separator, in
 * the locale's order: `1/15/2026` in en-US, `15.01.2026` in de-DE. Two
 * numbers are a day of this year, else a month and year, in that order
 * (Excel's rule for two-part dates). `undefined` when the text has another
 * shape, so the other forms read it.
 */
function numeric_date(text: string, dates: ShortDate): GeneralNumber | null | undefined {
  const parts = text.split(text.includes("/") ? "/" : dates.separator);
  if (parts.length < 2 || parts.length > 3 || !parts.every(is_date_number)) return undefined;
  const [first, second, third] = parts as [string, string, string | undefined];
  // A four-digit year first is the ISO order, which `parseDateInput` reads.
  const year_first = first.length === 4;
  if (year_first && dates.order !== "ymd") return undefined;
  if (third === undefined) {
    if (year_first) return first_of_month(Number(second), first);
    if (first.length > 2) return null;
    if (dates.order !== "dmy") return two_part_date(Number(first), second);
    return (
      (second.length <= 2 ? day_of_this_year(Number(second), Number(first)) : null) ??
      first_of_month(Number(first), second)
    );
  }
  const [year, month, day] = year_first
    ? [first, second, third]
    : dates.order === "dmy"
      ? [third, second, first]
      : [third, first, second];
  if (month.length > 2 || day.length > 2 || year.length === 1 || year.length === 3) return null;
  const serial = componentsToSerial(full_year(year), Number(month), Number(day), 0, 0, 0);
  return serial === null ? null : { value: serial, numberFormat: dates.code };
}

/**
 * A date with no time: the forms Excel's General reads, with numeric dates
 * in the order of the locale's short date.
 */
function general_date(text: string, dates: ShortDate): GeneralNumber | null {
  const numeric = numeric_date(text, dates);
  if (numeric !== undefined) return numeric;
  const day_month = DAY_MONTH_YEAR.exec(text);
  if (day_month) {
    const [, day, name, year] = day_month;
    const month = month_of(name!);
    const serial =
      month === 0
        ? null
        : componentsToSerial(
            year === undefined ? new Date().getFullYear() : full_year(year),
            month,
            Number(day),
            0,
            0,
            0,
          );
    if (serial === null) return null;
    return { value: serial, numberFormat: year === undefined ? "d-mmm" : "d-mmm-yy" };
  }
  const month_day = MONTH_DAY_YEAR.exec(text);
  if (month_day) {
    const [, name, day, year] = month_day;
    const month = month_of(name!);
    const serial =
      month === 0 ? null : componentsToSerial(Number(year), month, Number(day), 0, 0, 0);
    return serial === null ? null : { value: serial, numberFormat: "d-mmm-yy" };
  }
  const month_number = MONTH_NUMBER.exec(text);
  if (month_number) {
    const month = month_of(month_number[1]!);
    return month === 0 ? null : two_part_date(month, month_number[2]!);
  }
  const iso = parseDateInput(text);
  if (iso === null) return null;
  return { value: iso, numberFormat: Number.isInteger(iso) ? dates.code : `${dates.code} h:mm` };
}

const DATE_THEN_TIME = /^(.+?)\s+(\d{1,2}:\d{2}(?::\d{2})?(?:\s*[AaPp][Mm]?)?)$/;
const FRACTION = /^(-?)(\d+)\s+(\d+)\/(\d+)$/;
/**
 * The longest text the fraction, time and date forms read. The longest of
 * them, `September 30, 2026 12:59:59 PM`, has 30 characters; past this
 * limit a pasted or stored string skips them, so their backtracking stays
 * bounded (`DATE_THEN_TIME` is quadratic in the text's length).
 */
const MAX_DATE_TEXT_LENGTH = 40;

/**
 * The number Excel's General format reads from `text` (trimmed, not empty,
 * not a formula), with the number format it gives the cell; `null` when the
 * text stays text. `locale` sets the grouping and decimal separators and
 * the order of a numeric date.
 */
export function parseGeneralNumber(text: string, locale?: string): GeneralNumber | null {
  const number = general_number(text, separators_of(locale));
  if (number !== null) return number;
  if (text.length > MAX_DATE_TEXT_LENGTH) return null;

  const fraction = FRACTION.exec(text);
  if (fraction) {
    const [, sign, whole, numerator, denominator] = fraction;
    const over = Number(denominator);
    if (over === 0 || over > 99 || Number(numerator) >= over) return null;
    const value = Number(whole) + Number(numerator) / over;
    return { value: sign ? -value : value, numberFormat: over < 10 ? "# ?/?" : "# ??/??" };
  }

  const time = general_time(text);
  if (time !== null) return time;
  const dates = shortDateOf(locale);
  const date = general_date(text, dates);
  if (date !== null) return date;

  const stamp = DATE_THEN_TIME.exec(text);
  if (stamp) {
    const day = general_date(stamp[1]!, dates);
    const clock = general_time(stamp[2]!);
    if (day === null || clock === null || clock.value >= 1) return null;
    const seconds = clock.numberFormat?.includes("ss") === true;
    return {
      value: day.value + clock.value,
      numberFormat: `${dates.code} ${seconds ? "h:mm:ss" : "h:mm"}`,
    };
  }
  return null;
}

/**
 * Whether a number format shows a date (day or year parts), only a time, or
 * neither (`#`, `0` and `?` show numbers).
 */
export function numberFormatDateKind(format: string | undefined): "date" | "time" | null {
  if (format === undefined) return null;
  const visible = format.replace(/"[^"]*"|\[[^\]]*\]|\\./g, "");
  if (/[#0?]/.test(visible)) return null;
  if (/[dy]/i.test(visible)) return "date";
  return /[hs]/i.test(visible) || /\[[hms]+\]/i.test(format) ? "time" : null;
}

/** Three lowercase letters as one number: `jan` and `Jan` give the same key. */
function letter_key(text: string): number {
  return (
    ((text.charCodeAt(0) | 0x20) << 16) |
    ((text.charCodeAt(1) | 0x20) << 8) |
    (text.charCodeAt(2) | 0x20)
  );
}

const MONTH_KEYS = new Set(MONTHS.map(letter_key));

/**
 * Whether General could read `text` (trimmed, not empty) as a number, date or
 * time: it starts with a digit, a sign, `(`, a decimal point or a currency
 * symbol, or with the first three letters of an English month. Most text
 * fails on its first character, so it skips the parser without allocating.
 */
export function mayBeGeneralNumber(text: string): boolean {
  const first = text.charCodeAt(0);
  if (first >= 0x30 && first <= 0x39) return true;
  // + - ( . ,
  if (first === 0x2b || first === 0x2d || first === 0x28 || first === 0x2e || first === 0x2c) {
    return true;
  }
  // $ £ ¥ €
  if (first === 0x24 || first === 0xa3 || first === 0xa5 || first === 0x20ac) return true;
  const lower = first | 0x20;
  if (lower < 0x61 || lower > 0x7a || text.length < 3) return false;
  return MONTH_KEYS.has(letter_key(text));
}
