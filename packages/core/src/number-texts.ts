// What cells show for their numbers. The engine writes every text; this module
// asks for many at once and keeps them, so a number is formatted once and not
// once per frame. A text depends only on the number, its format and the
// locale, so nothing here ever goes stale and all grids share it.

import type { EngineInstance, NumberFormatter } from "@sheetwrite/wasm";

import { availableEngine } from "./engine.js";
import { formatColor } from "./number-colors.js";
import { isGeneralCode } from "./number-format-kind.js";
import { NAMED_LOCALES, packedNumberLocale } from "./number-locales.js";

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
  readonly texts: Map<number, ShownNumber>;

  /** A General number's texts by the characters they may take besides a minus sign. */
  readonly narrow: Map<number, readonly string[]>;
}

interface Source {
  readonly engine: EngineInstance;
  readonly formatter: NumberFormatter;
  readonly locales: Map<string, readonly string[]>;
}

const formats = new Map<string, NumberFormatTexts>();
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
    locales: new Map(NAMED_LOCALES.map((locale) => [locale, packedNumberLocale(locale)])),
  };
  source = current;

  const known = current.locales;
  const known_count = kept === undefined ? 0 : known.size;
  for (const locale of locales) {
    if (locale !== "" && !known.has(locale)) known.set(locale, packedNumberLocale(locale));
  }
  if (known.size !== known_count) current.formatter.setLocales([...known.values()].flat());

  return current.formatter;
}

/** Drops every kept text, such as when the host asks for memory. */
export function trimNumberTexts(): void {
  formats.clear();
  kept_texts = 0;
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
    found = { code, locale: tag, texts: new Map(), narrow: new Map() };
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

export function keepNumberText(format: NumberFormatTexts, value: number, shown: ShownNumber): void {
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
  return format === undefined || isGeneralCode(format)
    ? value
    : formatter_with([]).showText(value, format);
}

/** The CSS color a number takes from its format's section, such as `[Red]`. */
export function numberFormatColor(value: number, format: string | undefined): string | undefined {
  return format === undefined
    ? undefined
    : formatColor(shown_number(value, format, undefined).color);
}

/** What the engine reads in a typed text, by the kind `readEntries` numbers. */
export type TypedText =
  | { readonly kind: "text" | "error" | "formula" }
  | { readonly kind: "boolean"; readonly value: boolean }
  | {
      readonly kind: "number";
      readonly value: number;
      /** The format that shows the number as typed; absent for General. */
      readonly numberFormat?: string;
    };

const ENTRY_NUMBER = 1;
const ENTRY_BOOLEAN = 2;
const ENTRY_ERROR = 3;
const ENTRY_FORMULA = 4;

/** Reads a text as Excel reads it when it is typed into a cell of `locale`. */
export function readTypedText(text: string, locale = ""): TypedText {
  const formatter = formatter_with([locale]);
  const [kind, number = 0, format = 0] = formatter.readEntries([text], locale);

  if (kind === ENTRY_NUMBER) {
    const code = format === 0 ? "" : entry_format(formatter, locale, format);
    return code === ""
      ? { kind: "number", value: number }
      : { kind: "number", value: number, numberFormat: code };
  }

  if (kind === ENTRY_BOOLEAN) return { kind: "boolean", value: number === 1 };
  if (kind === ENTRY_ERROR) return { kind: "error" };
  return { kind: kind === ENTRY_FORMULA ? "formula" : "text" };
}

const entry_formats = new Map<string, readonly string[]>();

function entry_format(formatter: NumberFormatter, locale: string, index: number): string {
  let codes = entry_formats.get(locale);
  if (codes === undefined) {
    codes = formatter.entryFormats(locale);
    entry_formats.set(locale, codes);
  }

  return codes[index] ?? "";
}
