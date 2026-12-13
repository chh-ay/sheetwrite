import { formulaBarText } from "./cell-input.js";
import { isGeneralCode } from "./general-format.js";
import { formatNumberUncached } from "./number-format.js";
import { numberLocale } from "./number-locales.js";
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

/** A sheet's number formats: its cell styles' by style id, and its columns'. */
export interface FindSheetFormats {
  readonly styles: readonly ({ readonly numberFormat?: string } | undefined)[];
  readonly columns: readonly (
    | { readonly numberFormat?: string; readonly numberLocale?: string }
    | undefined
  )[];
}

/** The engine's Find, which takes a sheet's {@link FindFormatsTable}. */
interface FindFormatsEngine {
  findTextsFormats(
    sheet: number,
    locales: string[],
    codes: string[],
    styleCodes: Uint32Array,
    columnCodes: Uint32Array,
    columnTags: Uint32Array,
    formulas: boolean,
  ): boolean;
}

/**
 * Sends the engine's Find the number formats of the sheet at `handle`, so it
 * compares a number in a format by the text it shows (Look in: Values) or the
 * formula bar's text (Look in: Formulas). Send again after a format, locale or
 * Look in change. False, keeping nothing, while the engine's text family,
 * which formats, loads: send again once it arrives (`onEngineFamilies`).
 */
export function sendFindFormats(
  engine: FindFormatsEngine,
  handle: number,
  formats: FindSheetFormats,
  lookIn: FindLookIn,
): boolean {
  const table = find_formats_table(formats);
  return engine.findTextsFormats(
    handle,
    table.locales,
    table.codes,
    table.styleCodes,
    table.columnCodes,
    table.columnTags,
    lookIn === "formulas",
  );
}

/** The table of a sheet's cell styles and columns. */
function find_formats_table({ styles, columns }: FindSheetFormats): FindFormatsTable {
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
  for (let id = 0; id < styles.length; id++) style_codes[id] = index_of(styles[id]?.numberFormat);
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
      const shown = numberLocale(tag);
      locales.push(
        tag,
        shown.decimal,
        shown.group,
        shown.dateSeparator,
        shown.shortDate,
        shown.longTime,
        ...shown.monthNames,
        ...shown.monthAbbreviations,
        ...shown.dayNames,
        ...shown.dayAbbreviations,
      );
      index = tag_index.size + 1;
      tag_index.set(tag, index);
    }
    column_tags[col] = index;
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
  // The shared text cache keeps what the grid shows; a pass over a column would push it out.
  return look_in === "values"
    ? formatNumberUncached(value, format, locale)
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
