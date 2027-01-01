// What an entry in the cell editor makes of its cell: the value, and the
// number format when the cell had none.

import { cellEditText, type ParsedEntry, parseCellEntry } from "./cell-input.js";
import { shownFormat } from "./cell-look.js";
import { shownLook } from "./data-window-reads.js";
import { isGeneralCode } from "./number-format-kind.js";
import type { CellScalar, CellValue, Column } from "./types/cell.js";
import type { CellAddress } from "./types/coordinates.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Store } from "./types/store.js";
import type { Style } from "./types/style.js";

/** What a cell held when its editor opened, and the text it opened with. */
export interface OpenedCell {
  readonly text: string;
  /** Its formula, error or value. */
  readonly content: CellScalar;
}

/**
 * What an edit of the cell at `address` begins with, or null while the cell is still loading:
 * the `#GETTING_DATA` it reads as then is no content, and an edit must never store it.
 */
export function openedCell(
  store: Store,
  address: CellAddress,
  locale: string | undefined,
): OpenedCell | null {
  const formula = store.getFormula(address);
  if (formula !== null) return { text: formula, content: formula };
  if (store.getCellLoadState?.(address) === "unloaded") return null;

  const { error, resolved } = store.getCell(address);
  if (error) return { text: error, content: error };
  return {
    text: cellEditText(resolved, shownLook(store, address).numberFormat, locale),
    content: resolved,
  };
}

/**
 * What `input` makes in a cell of `column` that looks like `look`. The text the editor
 * `opened` with keeps the cell's number, of which a text has only 15 digits.
 */
export function typedEntry(
  input: string,
  look: PaintedStyle,
  column: Column | undefined,
  opened: OpenedCell | undefined,
): ParsedEntry {
  if (input === opened?.text && typeof opened.content === "number") {
    return { value: { kind: "literal", value: opened.content } };
  }

  return parseCellEntry(input, look.numberFormat, column?.numberLocale);
}

/**
 * The format an entry stores in a cell of `column`: what the cell showed, in
 * `entry_format`. `undefined` keeps the cell's format, as it does in a `set`: when the
 * entry brings none, and when the cell has one already.
 */
export function entryStyle(
  own: Style | null,
  look: PaintedStyle,
  column: Column | undefined,
  plain: Style | undefined,
  entry_format: string | undefined,
): Style | undefined {
  const { numberFormat: current } = look;
  if (entry_format === undefined || (current !== undefined && !isGeneralCode(current))) {
    return undefined;
  }

  return { ...shownFormat(own, column, plain), numberFormat: { code: entry_format } };
}

/** The text that enters `value` in a cell shown in `numberFormat`. */
export function entryText(
  value: CellValue,
  numberFormat: string | undefined,
  locale: string | undefined,
): string {
  if (value.kind === "formula") return value.src;
  if (value.kind === "error") return value.error;
  return value.kind === "literal" ? cellEditText(value.value, numberFormat, locale) : "";
}
