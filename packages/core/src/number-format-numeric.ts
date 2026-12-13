// The digit sections of a number format code, such as `#,##0.00_)`,
// `0.0E+00` or `"Total "0%`: placeholders filled from Excel's 15 significant
// decimal digits. The engine's TEXT (`eval/number_format.rs`) implements the
// same rules, and both read the cases of `test/fixtures/number-format-cases.json`.

import { formatGeneral, GENERAL_WIDTH } from "./general-format.js";

/** Significant decimal digits Excel keeps for a number. */
const SIGNIFICANT_DIGITS = 15;
const PERCENT_SCALE = 100;
const THOUSANDS_SCALE = 1_000;
const GROUP_SIZE = 3;

type NumericToken =
  | { readonly kind: "literal"; readonly text: string }
  /** `0` always shows a digit, `#` only a significant one, `?` a space for an insignificant one. */
  | { readonly kind: "digit"; readonly placeholder: "0" | "#" | "?" }
  | { readonly kind: "point" }
  | { readonly kind: "percent" }
  /** `E+` writes the exponent's sign always, `E-` only when it is negative. */
  | { readonly kind: "exponent"; readonly alwaysSigned: boolean }
  | { readonly kind: "general" };

/** A number format section with digit placeholders, parsed once per code. */
export interface NumericSection {
  readonly tokens: readonly NumericToken[];
  readonly grouped: boolean;
  /** Each comma right after the last digit placeholder divides the value by 1,000. */
  readonly thousandsScale: number;
  readonly percents: number;
  readonly integerPlaceholders: number;
  /**
   * Integer digits always written: the placeholders from the first `0` on,
   * so `0#` writes `05` and `#0` writes `5`.
   */
  readonly integerZeros: number;
  readonly fractionDigits: number;
  /** Exponent placeholders, or null when the section is not scientific. */
  readonly exponentDigits: number | null;
  readonly general: boolean;
}

/**
 * The symbol of a bracketed currency or locale tag, such as `€` in `[$€-407]`
 * or `CHF` in `[$CHF]`; an empty string for a locale tag alone (`[$-407]`),
 * and null for any other bracket (a color, a condition or elapsed time).
 */
export function bracketSymbol(content: string): string | null {
  if (!content.startsWith("$")) return null;
  const dash = content.indexOf("-", 1);
  return content.slice(1, dash < 0 ? content.length : dash);
}

const DATE_LETTER = /[dmyhs]/i;
const GENERAL_WORD = /^general/i;

/**
 * The digit section of `source`, or null when it has no digit placeholder or
 * holds a date or time letter outside quotes.
 */
export function compileNumericSection(source: string): NumericSection | null {
  const tokens: NumericToken[] = [];
  for (let index = 0; index < source.length; index++) {
    const char = source[index]!;
    if (char === "0" || char === "#" || char === "?") {
      tokens.push({ kind: "digit", placeholder: char });
    } else if (char === ".") tokens.push({ kind: "point" });
    else if (char === "%") tokens.push({ kind: "percent" });
    else if (char === '"') {
      const close = source.indexOf('"', index + 1);
      const end = close < 0 ? source.length : close;
      tokens.push({ kind: "literal", text: source.slice(index + 1, end) });
      index = end;
    } else if (char === "\\") {
      if (index + 1 < source.length) tokens.push({ kind: "literal", text: source[++index]! });
    } else if (char === "_") {
      // `_x` leaves the room of `x`, which TEXT and a cell's text write as one space.
      index++;
      tokens.push({ kind: "literal", text: " " });
    } else if (char === "*") {
      // `*x` repeats `x` to the cell's width, which only the cell's paint knows.
      index++;
    } else if (char === "[") {
      const close = source.indexOf("]", index + 1);
      if (close < 0) return null;
      const symbol = bracketSymbol(source.slice(index + 1, close));
      if (symbol) tokens.push({ kind: "literal", text: symbol });
      index = close;
    } else if ((char === "E" || char === "e") && /[+-]/.test(source[index + 1] ?? "")) {
      tokens.push({ kind: "exponent", alwaysSigned: source[++index] === "+" });
    } else if (GENERAL_WORD.test(source.slice(index))) {
      tokens.push({ kind: "general" });
      index += "general".length - 1;
    } else if (DATE_LETTER.test(char)) return null;
    else tokens.push({ kind: "literal", text: char });
  }
  return layout(tokens);
}

/** Where a section's placeholders sit, and what its commas do. */
function layout(raw: NumericToken[]): NumericSection | null {
  const integer_end = raw.findIndex((token) => token.kind === "point" || token.kind === "exponent");
  const integer_stop = integer_end < 0 ? raw.length : integer_end;
  let first_integer = -1;
  let last_integer = -1;
  let last_digit = -1;
  raw.forEach((token, index) => {
    if (token.kind !== "digit") return;
    last_digit = index;
    if (index < integer_stop) {
      if (first_integer < 0) first_integer = index;
      last_integer = index;
    }
  });
  const general = raw.some((token) => token.kind === "general");
  if (last_digit < 0 && !general) return null;

  // A comma between integer placeholders groups thousands. Commas right after
  // the last integer placeholder, or right after the last placeholder of all,
  // divide the value by 1,000 each. Other commas are literal text.
  const comma = (token: NumericToken) => token.kind === "literal" && token.text === ",";
  const scale_after = (end: number) => {
    let index = end + 1;
    while (index < raw.length && comma(raw[index]!)) index++;
    return index;
  };
  const integer_scale_end = last_integer < 0 ? -1 : scale_after(last_integer);
  const last_scale_end = scale_after(last_digit);
  let grouped = false;
  let thousands_scale = 0;
  const tokens = raw.filter((token, index) => {
    if (!comma(token)) return true;
    if (index > first_integer && index < last_integer) {
      grouped = true;
      return false;
    }
    if (
      (index > last_integer && index < integer_scale_end) ||
      (index > last_digit && index < last_scale_end)
    ) {
      thousands_scale += 1;
      return false;
    }
    return true;
  });

  let integer_placeholders = 0;
  let integer_zeros = 0;
  let fraction_digits = 0;
  let exponent_digits: number | null = null;
  let after_point = false;
  let percents = 0;
  for (const token of tokens) {
    if (token.kind === "point") after_point = true;
    // A `%` after the exponent is literal text (`0.0E+00%` writes `1.0E+00%` for 1).
    else if (token.kind === "percent") percents += exponent_digits === null ? 1 : 0;
    else if (token.kind === "exponent") exponent_digits = 0;
    else if (token.kind === "digit") {
      if (exponent_digits !== null) exponent_digits++;
      else if (after_point) fraction_digits++;
      else {
        integer_placeholders++;
        if (token.placeholder === "0" || integer_zeros > 0) integer_zeros++;
      }
    }
  }
  return {
    tokens,
    grouped,
    thousandsScale: thousands_scale,
    percents,
    integerPlaceholders: integer_placeholders,
    integerZeros: integer_zeros,
    fractionDigits: fraction_digits,
    exponentDigits: exponent_digits,
    general,
  };
}

/** `0.d1 d2 ... dn × 10^point`: at most 15 digits, no leading or trailing zero digits. */
interface Decimal {
  readonly digits: string;
  readonly point: number;
}

const ZERO: Decimal = { digits: "", point: 0 };

/** The 15 significant decimal digits of a finite magnitude. */
function decimal_of(magnitude: number): Decimal {
  if (magnitude === 0) return ZERO;
  const [mantissa = "", exponent = "0"] = magnitude
    .toExponential(SIGNIFICANT_DIGITS - 1)
    .split("e");
  const digits = mantissa.replace(".", "").replace(/0+$/u, "");
  return { digits, point: Number(exponent) + 1 };
}

/**
 * `decimal` with `places` digits after the point, rounded half away from
 * zero on its decimal digits, as Excel rounds what it shows.
 */
function round_decimal(decimal: Decimal, places: number): Decimal {
  const kept = decimal.point + places;
  if (kept < 0) return ZERO;
  if (kept >= decimal.digits.length) return decimal;
  let digits = decimal.digits.slice(0, kept);
  let point = decimal.point;
  if (decimal.digits.charCodeAt(kept) >= 53) {
    digits = digits.replace(/9+$/u, "");
    if (digits === "") {
      digits = "1";
      point += 1;
    } else {
      digits = digits.slice(0, -1) + String(Number(digits[digits.length - 1]) + 1);
    }
  }
  digits = digits.replace(/0+$/u, "");
  return digits === "" ? ZERO : { digits, point };
}

function integer_part(decimal: Decimal): string {
  if (decimal.point <= 0) return "";
  return decimal.digits.slice(0, decimal.point).padEnd(decimal.point, "0");
}

function fraction_part(decimal: Decimal): string {
  if (decimal.point >= 0) return decimal.digits.slice(decimal.point);
  return "0".repeat(-decimal.point) + decimal.digits;
}

/**
 * A scientific mantissa and exponent: the exponent is a multiple of the
 * section's integer placeholders (three in `##0.0E+0`), and the mantissa
 * keeps fewer integer digits than that multiple.
 */
function scientific(decimal: Decimal, section: NumericSection): [Decimal, number] {
  if (decimal.digits === "") return [ZERO, 0];
  const step = Math.max(1, section.integerPlaceholders);
  let exponent = Math.floor((decimal.point - 1) / step) * step;
  let mantissa = round_decimal(
    { ...decimal, point: decimal.point - exponent },
    section.fractionDigits,
  );
  if (mantissa.point > step) {
    exponent += step;
    mantissa = round_decimal(
      { ...decimal, point: decimal.point - exponent },
      section.fractionDigits,
    );
  }
  return [mantissa, exponent];
}

interface Separators {
  readonly decimal: string;
  readonly group: string;
}

/** Each locale's separators; a host uses a few locales, so the map stays small. */
const SEPARATOR_LIMIT = 32;
const separators_by_locale = new Map<string, Separators>();

function separators(locale: string): Separators {
  let found = separators_by_locale.get(locale);
  if (found === undefined) {
    const parts = new Intl.NumberFormat(locale).formatToParts(12_345.6);
    found = {
      decimal: parts.find((part) => part.type === "decimal")?.value ?? ".",
      group: parts.find((part) => part.type === "group")?.value ?? ",",
    };
    if (separators_by_locale.size >= SEPARATOR_LIMIT) separators_by_locale.clear();
    separators_by_locale.set(locale, found);
  }
  return found;
}

function grouped_digits(integer: string, group: string): string {
  let text = "";
  for (let index = 0; index < integer.length; index++) {
    if (index > 0 && (integer.length - index) % GROUP_SIZE === 0) text += group;
    text += integer[index];
  }
  return text;
}

function literal_text(token: NumericToken, decimal: string): string {
  if (token.kind === "literal") return token.text;
  if (token.kind === "percent") return "%";
  return token.kind === "point" ? decimal : "";
}

/**
 * `value` written with `section`: the sign of a negative that does not
 * round to zero, then the section's literals with its placeholders filled.
 * Integer digits fill the integer placeholders from the right, and digits
 * beyond them go before the first one; fraction digits fill from the left.
 */
export function renderNumericSection(
  section: NumericSection,
  value: number,
  locale: string,
): string {
  const marks = separators(locale);
  if (section.general) {
    return section.tokens
      .map((token) =>
        token.kind === "general"
          ? (formatGeneral(value, GENERAL_WIDTH, locale) ?? "")
          : literal_text(token, marks.decimal),
      )
      .join("");
  }
  const scaled =
    (Math.abs(value) * PERCENT_SCALE ** section.percents) /
    THOUSANDS_SCALE ** section.thousandsScale;
  if (!Number.isFinite(scaled)) return "";
  const exact = decimal_of(scaled);
  const [rounded, exponent] =
    section.exponentDigits === null
      ? [round_decimal(exact, section.fractionDigits), 0]
      : scientific(exact, section);
  // A scientific zero fills every integer placeholder with 0 (`##0.0E+0` shows `000.0E+0`).
  const zero_fill = section.exponentDigits !== null && rounded.digits === "";
  let integer = integer_part(rounded);
  const zeros = zero_fill ? section.integerPlaceholders : section.integerZeros;
  if (integer.length < zeros) integer = integer.padStart(zeros, "0");
  // Group marks count as characters here, so the placeholders take a group's
  // mark with its digits and the run before them keeps its own.
  if (section.grouped) integer = grouped_digits(integer, marks.group);
  const fraction = fraction_part(rounded);
  const overflow = Math.max(0, integer.length - section.integerPlaceholders);
  const missing = section.integerPlaceholders - (integer.length - overflow);

  let text = value < 0 && rounded.digits !== "" ? "-" : "";
  let integer_slot = 0;
  let fraction_slot = 0;
  let after_point = false;
  let in_exponent = false;
  let exponent_written = false;
  for (const token of section.tokens) {
    if (token.kind === "digit") {
      if (in_exponent) {
        if (!exponent_written) {
          text += String(Math.abs(exponent)).padStart(section.exponentDigits ?? 1, "0");
          exponent_written = true;
        }
      } else if (after_point) {
        const digit = fraction[fraction_slot];
        if (digit !== undefined) text += digit;
        else if (token.placeholder === "0") text += "0";
        else if (token.placeholder === "?") text += " ";
        fraction_slot++;
      } else {
        if (integer_slot === 0) text += integer.slice(0, overflow);
        if (integer_slot >= missing) text += integer[overflow + integer_slot - missing];
        else if (token.placeholder === "?") text += " ";
        integer_slot++;
      }
    } else if (token.kind === "point") {
      after_point = true;
      if (fraction !== "" || section.fractionDigits > 0) text += marks.decimal;
    } else if (token.kind === "exponent") {
      in_exponent = true;
      text += "E";
      if (exponent < 0) text += "-";
      else if (token.alwaysSigned) text += "+";
    } else text += literal_text(token, marks.decimal);
  }
  return text;
}
