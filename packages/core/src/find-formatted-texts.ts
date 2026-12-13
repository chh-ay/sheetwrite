import { formulaBarText } from "./cell-input.js";
import { isGeneralCode } from "./general-format.js";
import { formatNumberUncached } from "./number-format.js";
import { hasWildcards } from "./search-replace.js";
import type { CellScalar } from "./types/cell.js";
import type { SearchOptions } from "./types/grid.js";

/** Which text Find compares for a number: the formula bar's, or the shown one. */
export type FindLookIn = "formulas" | "values";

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
