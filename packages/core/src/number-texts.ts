// What cells show for their numbers. The engine writes every text; this module
// asks for many at once and keeps them, so a number is formatted once and not
// once per frame. A text depends only on the number, its format and the
// locale, so nothing here ever goes stale and all grids share it.

import type { EngineInstance, NumberFormatter } from "@sheetwrite/wasm";

import type { CellTexts } from "./cell-texts.js";
import { availableEngine } from "./engine.js";
import { formatColor } from "./number-colors.js";
import { isGeneralCode } from "./number-format-kind.js";
import { slopPackedNumberLocales } from "./number-locales.js";

const DEFAULT_LOCALE = "en-US";

/** How many texts stay before all are dropped; the next window asks again. */
const KEPT_TEXTS_LIMIT = 16_384;

export interface ShownNumber {
  readonly text: string;
  /** Excel's color number of the format's section, 1 to 56, or 0. */
  readonly color: number;
}

const NO_TEXT: ShownNumber = { text: "", color: 0 };

/** A format code in a locale, with the texts known for it. */
export interface NumberFormatTexts {
  /** Empty for General. */
  readonly code: string;
  /** Empty for US English, the engine's own. */
  readonly locale: string;
  /** Whether a text can show as something else than itself, such as in `@" kg"`. */
  readonly changesText: boolean;
  readonly texts: Map<number | string, ShownNumber>;

  /** A General number's texts by the characters they may take besides a minus sign. */
  readonly narrow: Map<number, readonly string[]>;
}

interface Source {
  readonly engine: EngineInstance;
  readonly formatter: NumberFormatter;
  /** The packed parts of the locales passed to it. */
  readonly packed: string[];
  readonly locales: Set<string>;
}

const formats = new Map<string, NumberFormatTexts>();
/** By the engine's number for it. */
const NUMBER_FORMS = ["decimal", "percent", "date", "time"] as const;
/** A workbook uses few codes, and Find asks once per cell. */
const NUMBER_FORM_LIMIT = 256;
const number_forms = new Map<string, (typeof NUMBER_FORMS)[number]>();
const text_decoder = new TextDecoder();
let kept_texts = 0;
let source: Source | undefined;

/** The formatter of the engine in use, which knows `locales`. */
function formatter_with(locales: Iterable<string>): NumberFormatter {
  const engine = availableEngine();
  // A formatter belongs to its engine, and a restart brings a new one.
  const kept = source?.engine === engine ? source : undefined;
  const current = kept ?? {
    engine,
    formatter: new engine.NumberFormatter(),
    packed: [],
    locales: new Set([""]),
  };
  source = current;

  const added = new Set<string>();
  for (const locale of locales) if (!current.locales.has(locale)) added.add(locale);
  if (added.size > 0) {
    // Throws for a tag that is no language, before any of them counts as known.
    const packed = slopPackedNumberLocales(added);
    if (packed.length > 0) {
      current.formatter.setLocales([...current.packed, ...packed]);
      current.packed.push(...packed);
    }
    for (const locale of added) current.locales.add(locale);
  }

  return current.formatter;
}

/** Drops every kept text, such as when the host asks for memory. */
export function trimNumberTexts(): void {
  formats.clear();
  kept_texts = 0;
}

/** What a number format makes of a number, as Excel's formula bar shows it. */
export function numberFormatForm(format: string | undefined): (typeof NUMBER_FORMS)[number] {
  if (!format) return "decimal";

  let form = number_forms.get(format);
  if (form === undefined) {
    form = NUMBER_FORMS[formatter_with([]).numberForm(format)] ?? "decimal";
    if (number_forms.size >= NUMBER_FORM_LIMIT) number_forms.clear();
    number_forms.set(format, form);
  }
  return form;
}

/**
 * Whether a number format shows a date (day, month or year parts), only a
 * time, or neither.
 */
export function numberFormatDateKind(format: string | undefined): "date" | "time" | null {
  const form = numberFormatForm(format);
  return form === "date" || form === "time" ? form : null;
}

export function numberFormatTexts(
  format: string | undefined,
  locale: string | undefined,
): NumberFormatTexts {
  const code = format === undefined || isGeneralCode(format) ? "" : format;
  const tag = locale === undefined || locale === DEFAULT_LOCALE ? "" : locale;
  // A locale tag has no line break, so no two formats share a key.
  const key = `${tag}\n${code}`;
  let found = formats.get(key);
  if (found === undefined) {
    // The text section is the one with `@`, or the fourth.
    const changes_text = code !== "@" && (code.includes("@") || code.split(";").length > 3);
    found = {
      code,
      locale: tag,
      changesText: changes_text,
      texts: new Map(),
      narrow: new Map(),
    };
    formats.set(key, found);
  }

  return found;
}

/** Numbers that wait for their texts, which one engine call brings. */
export class NumberTextRequest {
  private readonly numbers: number[] = [];
  private readonly indices: number[] = [];
  private readonly places: number[] = [];
  private readonly formats = new Map<NumberFormatTexts, number>();

  /** `places` is the room of a narrow General number in characters, 0 for enough. */
  add(value: number, format: NumberFormatTexts, places = 0): void {
    let index = this.formats.get(format);
    if (index === undefined) {
      index = this.formats.size;
      this.formats.set(format, index);
    }

    this.numbers.push(value);
    this.indices.push(index);
    this.places.push(places);
  }

  /** The texts in the order of `add`. */
  read(): ShownNumber[] {
    const count = this.numbers.length;
    if (count === 0) return [];

    const requested = [...this.formats.keys()];
    const block = formatter_with(requested.map((format) => format.locale)).showNumbers(
      Float64Array.from(this.numbers),
      Uint32Array.from(this.indices),
      requested.flatMap((format) => [format.code, format.locale]),
      Uint8Array.from(this.places),
    );

    const ends = new Uint32Array(block.buffer, block.byteOffset, count);
    const colors = block.subarray(ends.byteLength, ends.byteLength + count);
    const all_text = text_decoder.decode(block.subarray(ends.byteLength + count));
    const shown: ShownNumber[] = [];
    let start = 0;
    for (let index = 0; index < count; index++) {
      const end = ends[index] ?? start;
      shown.push({ text: all_text.slice(start, end), color: colors[index] ?? 0 });
      start = end;
    }

    return shown;
  }
}

/** What a cell shows for a text that is not an error. */
export function shownText(value: string, format: NumberFormatTexts): string {
  if (!format.changesText || value === "") return value;

  const known = format.texts.get(value);
  if (known !== undefined) return known.text;

  const text = formatter_with([]).showText(value, format.code);
  keepNumberText(format, value, { text, color: 0 });
  return text;
}

export function keepNumberText(
  format: NumberFormatTexts,
  value: number | string,
  shown: ShownNumber,
): void {
  format.texts.set(value, shown);
  kept_texts += 1;
}

export function keepNarrowTexts(
  format: NumberFormatTexts,
  value: number,
  texts: readonly string[],
): void {
  format.narrow.set(value, texts);
  kept_texts += texts.length;
}

/** Makes room before a batch, never within one. */
export function limitNumberTexts(): void {
  if (kept_texts > KEPT_TEXTS_LIMIT) trimNumberTexts();
}

function shown_number(
  value: number,
  format: string | undefined,
  locale: string | undefined,
): ShownNumber {
  if (!Number.isFinite(value)) return NO_TEXT;

  limitNumberTexts();
  const texts = numberFormatTexts(format, locale);
  let shown = texts.texts.get(value);
  if (shown === undefined) {
    const request = new NumberTextRequest();
    request.add(value, texts);
    shown = request.read()[0] ?? NO_TEXT;
    keepNumberText(texts, value, shown);
  }

  return shown;
}

/**
 * The text a cell shows for `value` in an Excel number format, such as
 * `1,234.50` for 1234.5 in `#,##0.00`. A text goes through the format's text
 * section. A date Excel cannot show is `#`, which fills its cell.
 *
 * The engine formats, so this needs `initSheetwrite()` first; the React, Vue and
 * Svelte components call it.
 *
 * @param value - The number, date serial or text.
 * @param format - An Excel number format code; General when left out.
 * @param locale - A BCP 47 tag for separators and names; US English when left out.
 */
export function formatNumber(value: number | string, format?: string, locale?: string): string {
  if (typeof value === "number") return shown_number(value, format, locale).text;

  limitNumberTexts();
  return shownText(value, numberFormatTexts(format, undefined));
}

/** The CSS color a number takes from its format's section, such as `[Red]`. */
export function numberFormatColor(value: number, format: string | undefined): string | undefined {
  return format === undefined
    ? undefined
    : formatColor(shown_number(value, format, undefined).color);
}

/** What a typed text is, as the engine's `readEntries` numbers it. */
export const ENTRY_TEXT = 0;
export const ENTRY_NUMBER = 1;
export const ENTRY_BOOLEAN = 2;

/** More than there are kinds: a kind and a format share one number. */
const ENTRY_KINDS = 8;

/**
 * Texts as Excel reads them when they are typed into cells of a locale, read
 * in one engine call. A paste asks for each of its cells, so nothing here
 * creates an object for one.
 */
export class TypedTexts {
  private readonly entries: Float64Array;
  private readonly formats: readonly string[];

  /** `format` is the cells' number format; General when left out. */
  constructor({ text, spans }: CellTexts, locale = "", format = "") {
    const formatter = formatter_with([locale]);
    this.entries = formatter.readEntries(text, spans, format, locale);
    this.formats = entry_formats_of(formatter, locale);
  }

  /** {@link ENTRY_NUMBER}, {@link ENTRY_BOOLEAN} or another kind of entry. */
  kindAt(index: number): number {
    return (this.entries[2 * index] ?? 0) % ENTRY_KINDS;
  }

  /** The number of a number, 1 or 0 for TRUE or FALSE. */
  numberAt(index: number): number {
    return this.entries[2 * index + 1] ?? 0;
  }

  /** The format that shows a number as typed; empty for General. */
  formatAt(index: number): string {
    return this.formats[Math.floor((this.entries[2 * index] ?? 0) / ENTRY_KINDS)] ?? "";
  }
}

/**
 * What the texts of a host's column of numbers are, or of dates with
 * `holdsDates`: a kind and a number for each, {@link ENTRY_TEXT} for a text
 * that doesn't fit.
 */
export function readColumnTexts({ text, spans }: CellTexts, holdsDates: boolean): Float64Array {
  return formatter_with([]).readColumn(text, spans, holdsDates);
}

const entry_formats = new Map<string, readonly string[]>();

/** The number formats typed text can give a cell of `locale`, which never change. */
function entry_formats_of(formatter: NumberFormatter, locale: string): readonly string[] {
  let formats = entry_formats.get(locale);
  if (formats === undefined) {
    formats = formatter.entryFormats(locale);
    entry_formats.set(locale, formats);
  }

  return formats;
}
