// `formatNumber`: a number shown with an Excel number-format code, as the
// grid paints it and the input parser, dialogs, filters and exports show it.
// Its only state is the caches of parsed codes, which the grid's `trimMemory`
// empties. The engine's own formatter (TEXT, `eval/number_format.rs`)
// implements the same codes.

import { FICTIONAL_LEAP_DAY_SERIAL, serialToDate, serialToWeekdayDate } from "./date-serial.js";
import { formatGeneral, GENERAL_WIDTH, isGeneralCode } from "./general-format.js";
import {
  bracketSymbol,
  compileNumericSection,
  groupedDigits,
  type NumericSection,
  renderNumericSection,
} from "./number-format-numeric.js";
import { numberLocale } from "./number-locales.js";

type DateTokenKind =
  | "year4"
  | "year2"
  | "month"
  | "monthShort"
  | "monthLong"
  /** `mmmmm`: the month name's first letter. */
  | "monthLetter"
  /** `/` outside quotes: the locale's date separator. */
  | "dateSeparator"
  | "minute"
  | "day"
  | "weekdayShort"
  | "weekdayLong"
  | "hour"
  | "second"
  /** `.0` to `.000` after seconds: tenths to thousandths; `text` holds the zeros. */
  | "secondFraction"
  /** `[h]`, `[m]` and `[s]`: elapsed time in hours, minutes or seconds. */
  | "elapsedHours"
  | "elapsedMinutes"
  | "elapsedSeconds"
  | "ampm"
  | "literal";

interface DateToken {
  kind: DateTokenKind;
  pad: boolean;
  text: string;
}

/** A section's condition, such as `[<=100]`: a comparison and the number it compares with. */
interface SectionCondition {
  readonly operator: "<" | "<=" | ">" | ">=" | "=" | "<>";
  readonly operand: number;
}

interface CompiledSection {
  readonly source: string;
  /** The CSS color of the section's `[Red]` or `[Color10]`, or null. */
  readonly color: string | null;
  readonly condition: SectionCondition | null;
  readonly dateTokens: readonly DateToken[] | null;
  /** The locale of a date section's `[$-407]` tag, whose month and day names it shows. */
  readonly namesLocale: string | undefined;
  readonly numeric: NumericSection | null;
  readonly fraction: FractionDescriptor | null;
  /** Holds `@`, the text placeholder. */
  readonly text: boolean;
  readonly literal: string;
}

/**
 * A fraction section, such as `# ?/?`, `?/?`, `# ??/100` or `#,##0 ??/??`:
 * literal text, an optional whole-number part, the numerator's and the
 * denominator's placeholders, and literal text after them. A fixed
 * denominator (`?/16`) is a number.
 */
interface FractionDescriptor {
  readonly prefix: string;
  /** The whole-number part's placeholders, without its grouping commas. */
  readonly integer: string | null;
  readonly grouped: boolean;
  readonly separator: string;
  readonly numerator: string;
  readonly denominator: string | number;
  readonly suffix: string;
}

interface CompiledFormat {
  readonly sections: readonly CompiledSection[];
  /**
   * The sections numbers choose from: all but a last one that holds `@`,
   * the text section. Empty for the Text format, `@` alone.
   */
  readonly numberSections: readonly CompiledSection[];
  /** Whether a number section has a color, so painting skips the rest when none does. */
  readonly colored: boolean;
  /** Whether a number section has a condition, which replaces the choice by sign. */
  readonly conditional: boolean;
}

export interface NumberFormatResourceStats {
  readonly compiledFormats: number;
  readonly numberFormatters: number;
  readonly formatCacheEntries: number;
  readonly numberFormatterCacheEntries: number;
  readonly numberTextEntries: number;
}

/*
 * The format caches below are page-wide, not owned by one grid. Their values
 * depend only on the format code and the locale, never on a grid or its data,
 * so grids that show the same formats share one entry. Each cache has a fixed
 * size limit, and `trimNumberFormatCaches` (called by `Grid.trimMemory`) drops
 * them all; the next format call builds what it needs again.
 */
const FORMAT_CACHE_LIMIT = 256;
const NUMBER_FORMATTER_CACHE_LIMIT = 128;
const format_cache = new Map<string, CompiledFormat>();
const number_formatter_cache = new Map<string, Intl.NumberFormat>();

/**
 * Rendered-text cache for numbers and dates. `Intl` formatting and date token
 * rendering dominate a repaint of formatted columns, and a scrolled frame
 * re-renders the same values repeatedly. The outer map is keyed by the format
 * code, then the locale, then the value, so a lookup never builds a composite
 * key string.
 *
 * Three bounds keep the cache small: at most `NUMBER_TEXT_GROUP_LIMIT`
 * (format, locale) groups, at most `NUMBER_TEXT_PER_GROUP_LIMIT` values in each
 * group, and nothing longer than `NUMBER_TEXT_MAX_TEXT_LENGTH` characters. The
 * worst case is therefore 8 × 512 = 4096 strings of at most 128 characters
 * (about one MiB of text), and the group keys are references to strings the
 * caller already holds.
 */
const NUMBER_TEXT_GROUP_LIMIT = 8;
const NUMBER_TEXT_PER_GROUP_LIMIT = 512;
const NUMBER_TEXT_MAX_TEXT_LENGTH = 128;
const number_text_cache = new Map<string, Map<string, Map<number, string>>>();
let number_text_groups = 0;

/** Drop the least recently added (format, locale) group. */
function drop_oldest_number_text_group(): void {
  const oldest_code = number_text_cache.keys().next();
  if (oldest_code.done) return;
  const by_locale = number_text_cache.get(oldest_code.value);
  if (by_locale === undefined) return;
  const oldest_locale = by_locale.keys().next();
  if (oldest_locale.done) {
    number_text_cache.delete(oldest_code.value);
    return;
  }
  by_locale.delete(oldest_locale.value);
  number_text_groups -= 1;
  if (by_locale.size === 0) number_text_cache.delete(oldest_code.value);
}

function lookup_number_text(code: string, locale: string, value: number): string | undefined {
  const by_locale = number_text_cache.get(code);
  if (by_locale === undefined) return undefined;
  const texts = by_locale.get(locale);
  if (texts === undefined) return undefined;
  const cached = texts.get(value);
  if (cached === undefined) return undefined;
  // Refresh recency so a scrolling window keeps the values it re-reads.
  texts.delete(value);
  texts.set(value, cached);
  return cached;
}

function remember_number_text(code: string, locale: string, value: number, text: string): string {
  // Long output is rare and would make the retained text unbounded.
  if (text.length > NUMBER_TEXT_MAX_TEXT_LENGTH) return text;
  let by_locale = number_text_cache.get(code);
  if (by_locale === undefined) {
    by_locale = new Map();
    number_text_cache.set(code, by_locale);
  }
  let texts = by_locale.get(locale);
  if (texts === undefined) {
    if (number_text_groups >= NUMBER_TEXT_GROUP_LIMIT) drop_oldest_number_text_group();
    texts = new Map();
    by_locale.set(locale, texts);
    number_text_groups += 1;
  }
  if (texts.delete(value)) texts.set(value, text);
  else {
    texts.set(value, text);
    if (texts.size > NUMBER_TEXT_PER_GROUP_LIMIT) {
      const oldest = texts.keys().next();
      if (!oldest.done) texts.delete(oldest.value);
    }
  }
  return text;
}
let compiled_formats = 0;
let number_formatters = 0;
let currency_symbol: string | undefined;

function split_raw_sections(code: string): string[] {
  const sections: string[] = [];
  let section = "";
  let quoted = false;
  for (let index = 0; index < code.length; index++) {
    const char = code[index]!;
    if (char === '"') quoted = !quoted;
    if (char === "\\" && index + 1 < code.length) {
      section += char + code[++index]!;
      continue;
    }
    if (char === ";" && !quoted) {
      sections.push(section);
      section = "";
    } else {
      section += char;
    }
  }
  sections.push(section);
  return sections.slice(0, 4);
}

function section_for(
  value: number,
  format: CompiledFormat,
): { section: CompiledSection; magnitude: number } {
  const sections = format.numberSections;
  const fallback = sections[0]!;
  if (format.conditional) return conditional_section(value, sections);
  if (value > 0 || sections.length === 1) return { section: fallback, magnitude: value };
  if (value < 0) {
    return sections[1] !== undefined
      ? { section: sections[1], magnitude: Math.abs(value) }
      : { section: fallback, magnitude: value };
  }
  return { section: sections[2] ?? fallback, magnitude: 0 };
}

function meets(value: number, condition: SectionCondition): boolean {
  const operand = condition.operand;
  switch (condition.operator) {
    case "<":
      return value < operand;
    case "<=":
      return value <= operand;
    case ">":
      return value > operand;
    case ">=":
      return value >= operand;
    case "=":
      return value === operand;
    case "<>":
      return value !== operand;
  }
}

/** Whether only negative numbers meet `condition`, as only they take a negative section. */
function only_negative(condition: SectionCondition): boolean {
  return condition.operator === "<"
    ? condition.operand <= 0
    : (condition.operator === "<=" || condition.operator === "=") && condition.operand < 0;
}

/**
 * The section a condition chooses: the first section whose condition `value`
 * meets, else the third section when the first two have conditions, else the
 * second. A section that only negative numbers meet shows the magnitude, as
 * Excel's negative section does; the other sections keep the sign.
 */
function conditional_section(
  value: number,
  sections: readonly CompiledSection[],
): { section: CompiledSection; magnitude: number } {
  const first = sections[0]!;
  const second = sections[1];
  const many = sections.length > 1;
  if (first.condition !== null && meets(value, first.condition)) {
    return { section: first, magnitude: many && only_negative(first.condition) ? -value : value };
  }
  if (second?.condition && meets(value, second.condition)) {
    return { section: second, magnitude: only_negative(second.condition) ? -value : value };
  }
  if (first.condition !== null && second?.condition) {
    return { section: sections[2] ?? first, magnitude: value };
  }
  return { section: first.condition !== null && second ? second : first, magnitude: value };
}

/** Excel's eight color names. */
const COLOR_NAMES = new Map([
  ["black", "#000000"],
  ["white", "#ffffff"],
  ["red", "#ff0000"],
  ["green", "#00ff00"],
  ["blue", "#0000ff"],
  ["yellow", "#ffff00"],
  ["magenta", "#ff00ff"],
  ["cyan", "#00ffff"],
]);

/** Excel's default palette, `[Color1]` to `[Color56]`. */
const PALETTE = [
  "#000000",
  "#ffffff",
  "#ff0000",
  "#00ff00",
  "#0000ff",
  "#ffff00",
  "#ff00ff",
  "#00ffff",
  "#800000",
  "#008000",
  "#000080",
  "#808000",
  "#800080",
  "#008080",
  "#c0c0c0",
  "#808080",
  "#9999ff",
  "#993366",
  "#ffffcc",
  "#ccffff",
  "#660066",
  "#ff8080",
  "#0066cc",
  "#ccccff",
  "#000080",
  "#ff00ff",
  "#ffff00",
  "#00ffff",
  "#800080",
  "#800000",
  "#008080",
  "#0000ff",
  "#00ccff",
  "#ccffff",
  "#ccffcc",
  "#ffff99",
  "#99ccff",
  "#ff99cc",
  "#cc99ff",
  "#ffcc99",
  "#3366ff",
  "#33cccc",
  "#99cc00",
  "#ffcc00",
  "#ff9900",
  "#ff6600",
  "#666699",
  "#969696",
  "#003366",
  "#339966",
  "#003300",
  "#333300",
  "#993300",
  "#993366",
  "#333399",
  "#333333",
];

const PALETTE_COLOR = /^color(\d{1,2})$/i;
const CONDITION = /^(<=|>=|<>|<|>|=)\s*(-?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)$/i;

/** The color and the condition in a section's brackets; colors and conditions take the first of each. */
function section_brackets(source: string): Pick<CompiledSection, "color" | "condition"> {
  let color: string | null = null;
  let condition: SectionCondition | null = null;
  let quoted = false;
  for (let index = 0; index < source.length; index++) {
    const char = source[index]!;
    if (char === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (char === "\\") index++;
    else if (char === "[") {
      const close = source.indexOf("]", index + 1);
      if (close < 0) break;
      const content = source.slice(index + 1, close);
      index = close;
      const named = COLOR_NAMES.get(content.toLowerCase());
      const palette = named === undefined ? PALETTE_COLOR.exec(content) : null;
      const test = named === undefined && palette === null ? CONDITION.exec(content) : null;
      if (named !== undefined) color ??= named;
      else if (palette !== null) color ??= PALETTE[Number(palette[1]) - 1] ?? null;
      else if (test !== null) {
        condition ??= {
          operator: test[1] as SectionCondition["operator"],
          operand: Number(test[2]),
        };
      }
    }
  }
  return { color, condition };
}

/**
 * The CSS color, such as `#ff0000`, of the section of `format` that `value`
 * takes, as Excel paints a section's `[Red]` or `[Color10]`; undefined when
 * that section has no color. The format compiles once and stays cached.
 */
export function numberFormatColor(value: number, format: string | undefined): string | undefined {
  if (format === undefined || !Number.isFinite(value)) return undefined;
  const compiled = compile_format(format);
  if (!compiled.colored) return undefined;
  return section_for(value, compiled).section.color ?? undefined;
}

function cache_value<K, V>(cache: Map<K, V>, key: K, value: V, limit: number): V {
  cache.set(key, value);
  if (cache.size > limit) {
    const oldest = cache.keys().next();
    if (!oldest.done) cache.delete(oldest.value);
  }
  return value;
}

/** Test-only deterministic formatter resource counters. */
export function getNumberFormatResourceStatsForTest(): NumberFormatResourceStats {
  let number_text_entries = 0;
  for (const by_locale of number_text_cache.values()) {
    for (const texts of by_locale.values()) number_text_entries += texts.size;
  }

  return {
    compiledFormats: compiled_formats,
    numberFormatters: number_formatters,
    formatCacheEntries: format_cache.size,
    numberFormatterCacheEntries: number_formatter_cache.size,
    numberTextEntries: number_text_entries,
  };
}

/**
 * Drop the compiled formats, the `Intl` formatters and the rendered number
 * text. The creation counters stay, so tests can see a rebuild.
 */
export function trimNumberFormatCaches(): void {
  format_cache.clear();
  number_formatter_cache.clear();
  number_text_cache.clear();
  number_text_groups = 0;
}

/** Test-only reset for isolated formatter resource assertions. */
export function resetNumberFormatResourcesForTest(): void {
  trimNumberFormatCaches();
  compiled_formats = 0;
  number_formatters = 0;
  currency_symbol = undefined;
}

function decode_literal(source: string): string {
  let output = "";
  let quoted = false;
  for (let index = 0; index < source.length; index++) {
    const char = source[index]!;
    if (char === '"') {
      quoted = !quoted;
      continue;
    }
    if (char === "\\" && index + 1 < source.length) {
      output += source[++index]!;
      continue;
    }
    // `_x` leaves the room of `x`, written as one space; `*x` fills the cell's width.
    if ((char === "_" || char === "*") && index + 1 < source.length && !quoted) {
      index++;
      if (char === "_") output += " ";
      continue;
    }
    if (char === "[" && !quoted) {
      const close = source.indexOf("]", index + 1);
      if (close >= 0) {
        output += bracketSymbol(source.slice(index + 1, close)) ?? "";
        index = close;
        continue;
      }
    }
    output += char;
  }
  return output.includes("¤") ? output.replaceAll("¤", get_currency_symbol()) : output;
}

function get_currency_symbol(): string {
  if (currency_symbol === undefined) {
    number_formatters += 1;
    const parts = new Intl.NumberFormat("en-US", {
      style: "currency",
      currency: "USD",
    }).formatToParts(0);
    currency_symbol = parts.find((part) => part.type === "currency")?.value ?? "$";
  }
  return currency_symbol;
}

/**
 * The elapsed-time token of the bracket `section[open..close]`: `[h]`, `[mm]`
 * and `[ss]` give hours, minutes and seconds; anything else (a color, a
 * condition or a locale) gives `null`.
 */
function elapsed_kind(section: string, open: number, close: number): DateTokenKind | null {
  if (close <= open + 1) return null;
  const lower = section[open + 1]!.toLowerCase();
  for (let index = open + 2; index < close; index++) {
    if (section[index]!.toLowerCase() !== lower) return null;
  }
  if (lower === "h") return "elapsedHours";
  if (lower === "m") return "elapsedMinutes";
  return lower === "s" ? "elapsedSeconds" : null;
}

/** Excel shows seconds to the thousandth at most. */
const MAX_SECOND_DIGITS = 3;
/** `mmmmm` writes the month's first letter. */
const MONTH_LETTER_RUN = 5;

function tokenize_date(section: string): DateToken[] {
  const tokens: DateToken[] = [];
  for (let index = 0; index < section.length;) {
    if (section[index] === '"') {
      const close = section.indexOf('"', index + 1);
      const end = close < 0 ? section.length : close;
      tokens.push({ kind: "literal", pad: false, text: section.slice(index + 1, end) });
      index = close < 0 ? section.length : close + 1;
      continue;
    }

    if (section[index] === "\\" && index + 1 < section.length) {
      tokens.push({ kind: "literal", pad: false, text: section[index + 1]! });
      index += 2;
      continue;
    }

    if (section[index] === "[") {
      const close = section.indexOf("]", index + 1);
      if (close < 0) {
        tokens.push({ kind: "literal", pad: false, text: "[" });
        index++;
        continue;
      }
      const kind = elapsed_kind(section, index, close);
      tokens.push(
        kind === null
          ? { kind: "literal", pad: false, text: decode_literal(section.slice(index, close + 1)) }
          : { kind, pad: close - index > 2, text: "" },
      );
      index = close + 1;
      continue;
    }

    const ampm = section.slice(index).match(/^(am\/pm|a\/p)/i)?.[0];
    if (ampm) {
      tokens.push({ kind: "ampm", pad: false, text: ampm });
      index += ampm.length;
      continue;
    }

    const lower = section[index]!.toLowerCase();
    if (lower === "y" || lower === "m" || lower === "d" || lower === "h" || lower === "s") {
      let end = index + 1;
      while (end < section.length && section[end]!.toLowerCase() === lower) end++;
      const run = end - index;
      if (lower === "y") tokens.push({ kind: run >= 3 ? "year4" : "year2", pad: false, text: "" });
      else if (lower === "m") {
        tokens.push({
          kind:
            run === MONTH_LETTER_RUN
              ? "monthLetter"
              : run >= 4
                ? "monthLong"
                : run === 3
                  ? "monthShort"
                  : "month",
          pad: run === 2,
          text: "",
        });
      } else if (lower === "d") {
        tokens.push({
          kind: run >= 4 ? "weekdayLong" : run === 3 ? "weekdayShort" : "day",
          pad: run === 2,
          text: "",
        });
      } else if (lower === "h") tokens.push({ kind: "hour", pad: run >= 2, text: "" });
      else tokens.push({ kind: "second", pad: run >= 2, text: "" });
      index = end;
      continue;
    }

    const previous = tokens[tokens.length - 1]?.kind;
    if (
      section[index] === "." &&
      section[index + 1] === "0" &&
      (previous === "second" || previous === "elapsedSeconds")
    ) {
      let end = index + 1;
      while (end < section.length && end - index <= MAX_SECOND_DIGITS && section[end] === "0") {
        end++;
      }
      tokens.push({ kind: "secondFraction", pad: false, text: section.slice(index + 1, end) });
      index = end;
      continue;
    }

    if (section[index] === "/") {
      tokens.push({ kind: "dateSeparator", pad: false, text: "" });
      index++;
      continue;
    }

    let literal = "";
    while (
      index < section.length &&
      !/[ymdhs"\\[/]/i.test(section[index]!) &&
      !/^(am\/pm|a\/p)/i.test(section.slice(index))
    ) {
      literal += section[index++]!;
    }

    tokens.push({ kind: "literal", pad: false, text: decode_literal(literal) });
  }

  resolve_month_minute(tokens);
  return tokens;
}

function compile_date_format(section: string): DateToken[] | null {
  let visible = "";
  let quoted = false;
  for (let index = 0; index < section.length; index++) {
    const char = section[index]!;
    if (char === "[" && !quoted) {
      const close = section.indexOf("]", index + 1);
      if (close >= 0) {
        // Elapsed time shows as a time; other brackets show nothing.
        if (elapsed_kind(section, index, close) !== null) visible += section[index + 1];
        index = close;
        continue;
      }
    }
    if (char === '"') quoted = !quoted;
    else if (char === "\\") index++;
    else if (!quoted) visible += char;
  }
  const tokens = /[ymdhs]/i.test(visible) && !/#/.test(visible) ? tokenize_date(section) : null;
  return tokens;
}

function resolve_month_minute(tokens: DateToken[]): void {
  for (let index = 0; index < tokens.length; index++) {
    if (tokens[index]!.kind !== "month") continue;
    let minute = false;
    const between = (kind: DateTokenKind) => kind === "literal" || kind === "dateSeparator";
    for (let previous = index - 1; previous >= 0; previous--) {
      if (between(tokens[previous]!.kind)) continue;
      const kind = tokens[previous]!.kind;
      minute = kind === "hour" || kind === "elapsedHours";
      break;
    }
    if (!minute) {
      for (let next = index + 1; next < tokens.length; next++) {
        if (between(tokens[next]!.kind)) continue;
        const kind = tokens[next]!.kind;
        minute = kind === "second" || kind === "elapsedSeconds";
        break;
      }
    }

    if (minute) tokens[index]!.kind = "minute";
  }
}

function compile_format(code: string): CompiledFormat {
  const cached = format_cache.get(code);
  if (cached) return cached;
  const sections = split_raw_sections(code).map((source): CompiledSection => ({
    source,
    ...section_brackets(source),
    dateTokens: compile_date_format(source),
    namesLocale: names_locale(source),
    numeric: compileNumericSection(
      source.includes("¤") ? source.replaceAll("¤", get_currency_symbol()) : source,
    ),
    fraction: parse_fraction(source),
    text: has_text_placeholder(source),
    literal: decode_literal(source),
  }));
  // A last section that holds `@` is the text section, which numbers skip.
  const number_sections =
    sections.length < 4 && sections[sections.length - 1]!.text ? sections.slice(0, -1) : sections;
  const compiled = {
    sections,
    numberSections: number_sections,
    colored: number_sections.some((section) => section.color !== null),
    conditional: number_sections.some((section) => section.condition !== null),
  };
  compiled_formats += 1;
  return cache_value(format_cache, code, compiled, FORMAT_CACHE_LIMIT);
}

const SECONDS_PER_DAY = 86_400;
const SECONDS_PER_HOUR = 3_600;
const SECONDS_PER_MINUTE = 60;
/** Excel's last date, 31 December 9999. */
const LAST_DATE_SERIAL = 2_958_465;

/**
 * The text of a date or time Excel cannot show: a negative serial or one past
 * 31 December 9999. Excel fills such a cell with `#` at any width, and TEXT
 * gives `#VALUE!`; the grid's paint widens this to the cell.
 */
const DATE_OUT_OF_RANGE_TEXT = "#";

/**
 * Whether `text`, `formatNumber`'s text of `value` with `format`, is a date
 * Excel cannot show, which fills its cell with `#` at any width.
 */
export function isDateOutOfRange(text: string, value: number, format: string | undefined): boolean {
  if (text !== DATE_OUT_OF_RANGE_TEXT || isGeneralCode(format)) return false;
  const { section, magnitude } = section_for(value, compile_format(format ?? ""));
  return (
    section.dateTokens !== null &&
    section.fraction === null &&
    render_date(magnitude, section.dateTokens, "en-US", undefined) === DATE_OUT_OF_RANGE_TEXT
  );
}

/** The locales a `[$-LCID]` tag names, by their Windows locale ID. */
const LCID_LOCALES: Readonly<Record<number, string>> = {
  0x409: "en-US",
  0x809: "en-GB",
  0x407: "de-DE",
  0x40c: "fr-FR",
};
/** A locale ID's language and region: its low 16 bits; higher digits pick a calendar. */
const LCID_MASK = 0xffff;
const LOCALE_TAG = /\[\$[^\]-]*-([0-9A-Fa-f]+)\]/u;

/** The locale whose names a section's `[$-407]` or `[$€-407]` tag asks for, when it is a known one. */
function names_locale(section: string): string | undefined {
  const tag = LOCALE_TAG.exec(section)?.[1];
  return tag === undefined ? undefined : LCID_LOCALES[Number.parseInt(tag, 16) & LCID_MASK];
}

/**
 * Render date tokens for a serial, rounded to the second, or to the fraction
 * of a second the code shows, as Excel shows it, with `locale`'s separators
 * and the names of `names_tag`'s locale, else `locale`'s. Serial 0 is 0
 * January 1900. `serialToDate` gives serial 60 as 28 February 1900, which has
 * the year and month Excel shows for its fictional 29 February, so only the
 * day of the month changes. Weekday names follow Excel's count through
 * `serialToWeekdayDate`, which differs from the real date's before 1 March
 * 1900. Elapsed time (`[h]:mm:ss`) counts from serial 0.
 */
function render_date(
  serial: number,
  tokens: readonly DateToken[],
  locale: string,
  names_tag: string | undefined,
): string {
  const fraction_digits = tokens.find((token) => token.kind === "secondFraction")?.text.length ?? 0;
  const fraction_scale = 10 ** fraction_digits;
  const units = Math.round(serial * SECONDS_PER_DAY * fraction_scale);
  const total_seconds = Math.floor(units / fraction_scale);
  const days = Math.floor(total_seconds / SECONDS_PER_DAY);
  if (serial < 0 || days > LAST_DATE_SERIAL) return DATE_OUT_OF_RANGE_TEXT;
  const day_seconds = total_seconds - days * SECONDS_PER_DAY;
  // Day 0 has January 1900's names and year.
  const date = serialToDate(Math.max(days, 1));
  const year = date.getUTCFullYear();
  const month = date.getUTCMonth() + 1;
  const day = days === 0 ? 0 : days === FICTIONAL_LEAP_DAY_SERIAL ? 29 : date.getUTCDate();
  const hour24 = Math.floor(day_seconds / SECONDS_PER_HOUR);
  const minute = Math.floor(day_seconds / SECONDS_PER_MINUTE) % SECONDS_PER_MINUTE;
  const second = day_seconds % SECONDS_PER_MINUTE;
  const uses_am_pm = tokens.some((token) => token.kind === "ampm");
  // A `[$-407]` tag changes the names; the separators stay the cell's locale's (read off in Excel).
  const separators = numberLocale(locale);
  const names = names_tag === undefined ? separators : numberLocale(names_tag);
  let output = "";
  for (const token of tokens) {
    switch (token.kind) {
      case "literal":
        output += token.text;
        break;

      case "year4":
        output += String(year).padStart(4, "0");
        break;

      case "year2":
        output += String(((year % 100) + 100) % 100).padStart(2, "0");
        break;

      case "month":
        output += token.pad ? String(month).padStart(2, "0") : String(month);
        break;

      case "monthShort":
        output += names.monthAbbreviations[month - 1];
        break;

      case "monthLong":
        output += names.monthNames[month - 1];
        break;

      case "monthLetter":
        output += names.monthNames[month - 1]?.[0] ?? "";
        break;

      case "minute":
        output += token.pad ? String(minute).padStart(2, "0") : String(minute);
        break;

      case "day":
        output += token.pad ? String(day).padStart(2, "0") : String(day);
        break;

      case "weekdayShort":
        output += names.dayAbbreviations[serialToWeekdayDate(days).getUTCDay()];
        break;

      case "weekdayLong":
        output += names.dayNames[serialToWeekdayDate(days).getUTCDay()];
        break;

      case "dateSeparator":
        output += separators.dateSeparator;
        break;

      case "hour": {
        const hour = uses_am_pm ? hour24 % 12 || 12 : hour24;
        output += token.pad ? String(hour).padStart(2, "0") : String(hour);
        break;
      }

      case "second":
        output += token.pad ? String(second).padStart(2, "0") : String(second);
        break;

      case "secondFraction":
        output += `${separators.decimal}${String(units % fraction_scale).padStart(fraction_digits, "0")}`;
        break;

      case "elapsedHours":
      case "elapsedMinutes":
      case "elapsedSeconds": {
        const count =
          token.kind === "elapsedHours"
            ? Math.floor(total_seconds / 3600)
            : token.kind === "elapsedMinutes"
              ? Math.floor(total_seconds / 60)
              : total_seconds;
        output += token.pad ? String(count).padStart(2, "0") : String(count);
        break;
      }

      case "ampm":
        // `A/P` writes the letter as written (`a/p` gives `a` or `p`); `AM/PM` writes AM or PM.
        if (token.text.length === "a/p".length) output += token.text[hour24 < 12 ? 0 : 2];
        else output += hour24 < 12 ? "AM" : "PM";
        break;
    }
  }

  return output;
}

/** Whether a section holds `@` outside quotes and escapes. */
function has_text_placeholder(section: string): boolean {
  let quoted = false;
  for (let index = 0; index < section.length; index++) {
    const char = section[index]!;
    if (char === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (char === "\\") index++;
    else if (char === "@") return true;
  }
  return false;
}

/** The index of the fraction's `/`, outside quotes, escapes and brackets, or -1. */
function fraction_slash(section: string): number {
  let quoted = false;
  for (let index = 0; index < section.length; index++) {
    const char = section[index]!;
    if (char === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (char === "\\") index++;
    else if (char === "[") {
      const close = section.indexOf("]", index + 1);
      if (close >= 0) index = close;
    } else if (char === "/") return index;
  }
  return -1;
}

/**
 * The literal text of a stretch of a fraction code, or `null` when it holds a
 * number placeholder, percent, exponent, `General` or a date letter.
 */
function fraction_literal(source: string): string | null {
  let visible = "";
  let quoted = false;
  for (let index = 0; index < source.length; index++) {
    const char = source[index]!;
    if (char === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (char === "\\" || char === "_" || char === "*") index++;
    else if (char === "[") {
      const close = source.indexOf("]", index + 1);
      if (close >= 0) index = close;
    } else visible += char;
  }
  return /[0#?%dmyhsg]|e[+-]/i.test(visible) ? null : decode_literal(source);
}

/**
 * The fraction layout of a section, or `null` when it is not one: a `/` with
 * digit placeholders right before it and placeholders or digits right after.
 */
function parse_fraction(section: string): FractionDescriptor | null {
  const slash = fraction_slash(section);
  if (slash < 0) return null;
  const head = section.slice(0, slash);
  const tail = section.slice(slash + 1);
  const denominator_text = /^[0-9#?]*/.exec(tail)![0];
  const numerator = /[0#?]+$/.exec(head)?.[0];
  if (denominator_text === "" || numerator === undefined) return null;
  const before = head.slice(0, head.length - numerator.length);
  // The whole-number part: the last run of placeholders and grouping commas
  // before the numerator, apart from it by literal text.
  const integer = /([0#?,]*[0#?])([^0#?]*)$/.exec(before);
  const prefix = fraction_literal(integer ? before.slice(0, integer.index) : before);
  const separator = integer ? fraction_literal(integer[2]!) : "";
  const suffix = fraction_literal(tail.slice(denominator_text.length));
  if (prefix === null || separator === null || suffix === null) return null;
  return {
    prefix,
    integer: integer ? integer[1]!.replaceAll(",", "") : null,
    grouped: integer?.[1]!.includes(",") ?? false,
    separator,
    numerator,
    denominator: /^[1-9][0-9]*$/.test(denominator_text)
      ? Number(denominator_text)
      : denominator_text,
    suffix,
  };
}
/**
 * A whole number's digits as Excel writes them: at most 15 significant
 * digits, then zeros, so a huge whole part reads as TEXT() writes it.
 */
function integer_digits(value: number): string {
  const key = "integer-digits";
  const cached = number_formatter_cache.get(key);
  if (cached) return cached.format(value);
  number_formatters += 1;
  return cache_value(
    number_formatter_cache,
    key,
    new Intl.NumberFormat("en-US", { maximumSignificantDigits: 15, useGrouping: false }),
    NUMBER_FORMATTER_CACHE_LIMIT,
  ).format(value);
}

/** A number rounded to the 15 significant digits Excel keeps. */
function significant(value: number): number {
  return Number(value.toPrecision(15));
}

/**
 * The fraction Excel writes for `value` with a denominator of at most
 * `max_denominator`, as numerator and denominator: the last convergent of
 * `value`'s continued fraction within the bound, computed in doubles as Excel
 * computes it. Excel takes no semiconvergent, so `0.14159265` with `??/??`
 * is 1/7, not the closer 14/99 (read off in Excel 16.0 on 3,024 fractions).
 */
function excel_fraction(value: number, max_denominator: number): [number, number] {
  // The two latest convergents, oldest first, starting from 0/1 and 1/0.
  let [p0, q0, p1, q1] = [0, 1, 1, 0];
  let rest = value;
  for (;;) {
    const term = Math.floor(rest);
    const q = term * q1 + q0;
    if (q > max_denominator) return [p1, q1];
    [p0, q0, p1, q1] = [p1, q1, term * p1 + p0, q];
    if (rest === term) return [p1, q1];
    rest = 1 / (rest - term);
  }
}

/** `0` pads with a zero, `?` with a space, `#` with nothing. */
function placeholder_pad(placeholders: string): string {
  return placeholders.replaceAll("#", "").replaceAll("?", " ");
}

/**
 * The value as Excel writes it with a fraction code: an optional whole
 * number, then the closest fraction the denominator allows. A fraction that
 * rounds to zero leaves spaces in its place, as wide as the numerator, the
 * slash and the denominator, and one that rounds to a whole carries into the
 * whole number. The numerator is right-aligned in its placeholders and the
 * denominator left-aligned. A negative keeps its sign when a whole number is
 * shown, even one that rounds to `-0`; without one, a fraction that rounds to
 * zero has no sign.
 */
function render_fraction(value: number, fraction: FractionDescriptor, locale: string): string {
  const magnitude = significant(Math.abs(value));
  let whole = 0;
  let part = magnitude;
  if (fraction.integer !== null) {
    whole = Math.trunc(magnitude);
    part = significant(magnitude - whole);
  }
  const fixed = typeof fraction.denominator === "number";
  const [rounded, denominator] =
    typeof fraction.denominator === "number"
      ? [Math.round(significant(part * fraction.denominator)), fraction.denominator]
      : excel_fraction(part, 10 ** fraction.denominator.length - 1);
  let numerator = rounded;
  if (fraction.integer !== null && numerator >= denominator) {
    whole += 1;
    numerator = 0;
  }

  let text = value < 0 && (fraction.integer !== null || numerator > 0) ? "-" : "";
  text += fraction.prefix;
  if (fraction.integer !== null) {
    const digits = whole > 0 ? integer_digits(whole) : "";
    let integer =
      placeholder_pad(
        fraction.integer.slice(0, Math.max(0, fraction.integer.length - digits.length)),
      ) + digits;
    if (integer.trim() === "" && numerator === 0) integer = "0";
    text +=
      fraction.grouped && /^\d+$/.test(integer)
        ? groupedDigits(integer, numberLocale(locale).group)
        : integer;
    text += fraction.separator;
    if (numerator === 0) {
      const width = fraction.numerator.length + 1 + String(fraction.denominator).length;
      return text + " ".repeat(width) + fraction.suffix;
    }
  }
  const numerator_text = integer_digits(numerator);
  text += placeholder_pad(
    fraction.numerator.slice(0, Math.max(0, fraction.numerator.length - numerator_text.length)),
  );
  text += `${numerator_text}/`;
  const denominator_text = integer_digits(denominator);
  text += fixed
    ? denominator_text
    : denominator_text +
      placeholder_pad(String(fraction.denominator).slice(denominator_text.length));
  return text + fraction.suffix;
}

/**
 * Deterministic Excel-style number/date formatter. Supports explicit locale
 * separators, percent/scientific notation, UTC date/time tokens, four-section
 * positive/negative/zero/text codes, fractions (`# ?/?`, `# ??/16`), quoted
 * literals, and backslash escapes. `General` formats exactly like an omitted
 * code, and so does the Text format `@` for a number.
 *
 * @param value - The number to format; a string is placed into the code's text section.
 * @param format - Excel number-format code, such as `#,##0.00` or `yyyy-mm-dd`;
 *   when it is omitted, the value is formatted as with `General`.
 * @param locale - BCP 47 locale for the decimal and group separators; defaults to `en-US`.
 * @returns The value as Excel would show it with that code.
 */
export function formatNumber(value: number | string, format?: string, locale = "en-US"): string {
  const code = isGeneralCode(format) ? undefined : format;
  if (typeof value === "string") {
    if (!code) return value;
    const text_section = compile_format(code).sections[3];
    return text_section === undefined ? value : text_section.literal.replaceAll("@", value);
  }
  if (!Number.isFinite(value)) return "";

  const format_code = code ?? "";
  const cached = lookup_number_text(format_code, locale, value);
  if (cached !== undefined) return cached;
  return remember_number_text(format_code, locale, value, render_number_text(value, code, locale));
}

/**
 * {@link formatNumber} of a number, without its shared text cache: for a
 * pass over a whole column, such as Find's, whose values would only push out
 * the ones on screen.
 */
export function formatNumberUncached(value: number, format: string, locale = "en-US"): string {
  if (!Number.isFinite(value)) return "";
  return render_number_text(value, isGeneralCode(format) ? undefined : format, locale);
}

/** Uncached format core; `formatNumber` owns the shared text cache. */
function render_number_text(value: number, code: string | undefined, locale: string): string {
  if (!code) return formatGeneral(value, GENERAL_WIDTH, locale) ?? "";

  const format = compile_format(code);
  // A text format, such as `"Code "@`, shows a number as General would.
  if (format.numberSections.length === 0) return formatGeneral(value, GENERAL_WIDTH, locale) ?? "";
  const { section, magnitude } = section_for(value, format);
  if (section.fraction) return render_fraction(magnitude, section.fraction, locale);
  if (section.dateTokens) {
    return render_date(magnitude, section.dateTokens, locale, section.namesLocale);
  }

  if (!section.numeric) return section.literal.replaceAll("@", "");
  // Only the first-section fallback keeps a negative magnitude, and its sign
  // goes before all literals.
  return renderNumericSection(section.numeric, magnitude, locale);
}
