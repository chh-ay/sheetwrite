import type { CellStore } from "@sheetwrite/wasm";

import { formulaBarText } from "./cell-input.js";
import { isGeneralCode } from "./number-format-kind.js";
import { NAMED_LOCALES, packedNumberLocale } from "./number-locales.js";
import { formatNumber } from "./number-texts.js";
import { hasWildcards } from "./search-replace.js";
import type { CellScalar } from "./types/cell.js";
import type { SearchOptions } from "./types/grid.js";

/** Which text Find compares for a number: the formula bar's, or the shown one. */
export type FindLookIn = "formulas" | "values";

/**
 * A sheet's number formats as the engine's Find takes them: the distinct
 * codes, and by style id and by column a code's index plus one (0 for
 * none); each column's locale index plus one (0 for US English, the
 * engine's own), and each other locale packed once, in the order
 * `findTextsFormats` reads.
 */
interface FindFormatsTable {
  readonly locales: string[];
  readonly codes: string[];
  readonly styleCodes: Uint32Array;
  readonly columnCodes: Uint32Array;
  readonly columnTags: Uint32Array;
}

/** Options of the engine's Find scan. */
export interface FindScanOptions {
  matchCase?: boolean;
  wholeCell?: boolean;
  columns?: number[];
  lookIn?: FindLookIn;
}

/** A sheet's number formats: those of its styles by number, and its columns'. */
export interface FindSheetFormats {
  /** The first is for cells that show the format of their column. */
  readonly styles: readonly { readonly numberFormat?: string }[];
  readonly columns: readonly (
    | { readonly numberFormat?: string; readonly numberLocale?: string }
    | undefined
  )[];
}

/** The engine's Find, which takes a sheet's {@link FindFormatsTable}. */
type FindFormatsEngine = Pick<CellStore, "findTextsFormats" | "findTextsEnd">;

/**
 * What the engine has after {@link sendFindFormats}: the formats it had
 * already, new ones, or none while its text family, which formats, loads.
 */
export type FindFormatsState = "unchanged" | "sent" | "loading";

/**
 * The formats each engine store holds, by sheet handle, as
 * {@link formats_signature} writes them. Kept by store: grids can share one,
 * and a store that replaces another starts without any.
 */
const held_formats = new WeakMap<FindFormatsEngine, Map<number, string>>();

/** What the engine's Find reads of a sheet's formats, to tell when it changes. */
function formats_signature({ styles, columns }: FindSheetFormats, look_in: FindLookIn): string {
  const column_formats = columns.map(
    (column) => `${column?.numberFormat}\u0001${column?.numberLocale}`,
  );

  // The style table only grows.
  return `${look_in}\u0002${styles.length}\u0002${column_formats.join("\u0002")}`;
}

/**
 * Gives the engine's Find the number formats of the sheet at `handle`, unless it
 * holds them, so it compares a number in a format by the text it shows (Look in:
 * Values) or the formula bar's text (Look in: Formulas). While the state is
 * `loading`, call again once the text family arrives (`onEngineFamilies`).
 */
export function sendFindFormats(
  engine: FindFormatsEngine,
  handle: number,
  formats: FindSheetFormats,
  look_in: FindLookIn,
): FindFormatsState {
  const held = held_formats.get(engine) ?? new Map<number, string>();
  const signature = formats_signature(formats, look_in);
  if (held.get(handle) === signature) return "unchanged";

  const table = numberFormatTable(formats);
  const is_held = engine.findTextsFormats(
    handle,
    table.locales,
    table.codes,
    table.styleCodes,
    table.columnCodes,
    table.columnTags,
    look_in === "formulas",
  );
  if (!is_held) return "loading";

  held_formats.set(engine, held.set(handle, signature));
  return "sent";
}

/** Drops what the engine's Find wrote ahead, and the number formats it holds. */
export function endFindTexts(engine: FindFormatsEngine): void {
  engine.findTextsEnd();
  held_formats.delete(engine);
}

/** The table of a sheet's cell styles and columns, as Find and the CSV export take it. */
export function numberFormatTable({ styles, columns }: FindSheetFormats): FindFormatsTable {
  const codes: string[] = [];
  const code_index = new Map<string, number>();
  const index_of = (code: string | undefined): number => {
    if (code === undefined) return 0;
    let index = code_index.get(code);
    if (index === undefined) {
      index = codes.push(code);
      code_index.set(code, index);
    }
    return index;
  };
  const style_codes = new Uint32Array(styles.length);
  // A cell with a format of its own takes nothing from its column, so none means General.
  for (let id = 1; id < styles.length; id++) {
    style_codes[id] = index_of(styles[id]?.numberFormat ?? "General");
  }
  const column_codes = new Uint32Array(columns.length);
  const column_tags = new Uint32Array(columns.length);
  const locales: string[] = [];
  const tag_index = new Map<string, number>();
  for (let col = 0; col < columns.length; col++) {
    const column = columns[col];
    column_codes[col] = index_of(column?.numberFormat);
    const tag = column?.numberLocale;
    if (tag === undefined || tag === "en-US") continue;
    let index = tag_index.get(tag);
    if (index === undefined) {
      locales.push(...packedNumberLocale(tag));
      index = tag_index.size + 1;
      tag_index.set(tag, index);
    }
    column_tags[col] = index;
  }
  // A code such as `[$-407]mmmm` shows another locale's names.
  if (codes.some((code) => code.includes("[$-"))) {
    for (const tag of NAMED_LOCALES)
      if (!tag_index.has(tag)) locales.push(...packedNumberLocale(tag));
  }

  return {
    locales,
    codes,
    styleCodes: style_codes,
    columnCodes: column_codes,
    columnTags: column_tags,
  };
}

/**
 * The text Find compares for a number in a number format other than General,
 * as Excel's Find does: the formula bar's text (`1/15/2026`, `15%`) when it
 * looks in formulas, the shown text (`$4.50`) when it looks in values. Null
 * for anything else, and for a number the formula bar shows as stored, which
 * the engine compares as it is.
 */
export function formattedNumberText(
  value: CellScalar | undefined,
  format: string | undefined,
  locale: string | undefined,
  look_in: FindLookIn,
): string | null {
  if (typeof value !== "number" || format === undefined || isGeneralCode(format)) return null;
  return look_in === "values"
    ? formatNumber(value, format, locale)
    : formulaBarText(value, format, locale);
}

/** Only `#`: the text of a date the cell cannot show, which Excel fills with `#`. */
const FILL = /^#+$/u;

/** Whether `text`, a formatted number's, is a date Excel fills with `#` because it cannot show it. */
export function isFilledText(text: string): boolean {
  return FILL.test(text);
}

/**
 * Whether `query` finds a date Excel fills with `#`: as Excel's Find reads
 * it, a plain query of only `#`, as a part of the cell and never the whole
 * cell, whatever the fill's length. No other query does, the number's own
 * text included.
 */
export function findsFilledDate(query: string, opts: SearchOptions): boolean {
  return FILL.test(query) && !hasWildcards(query) && opts.wholeCell !== true;
}
