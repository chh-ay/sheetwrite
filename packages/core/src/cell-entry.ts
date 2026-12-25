// What an entry in the cell editor makes of its cell: the value, and the
// number format when the cell had none.

import { cellEditText, type ParsedEntry, parseCellEntry } from "./cell-input.js";
import { shownFormat } from "./cell-look.js";
import type { EditNavigate } from "./editor.js";
import { isGeneralCode } from "./number-format-kind.js";
import type { CellScalar, CellValue, Column } from "./types/cell.js";
import type { CellAddress } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Style } from "./types/style.js";

/** What a cell held when its editor opened, and the text it opened with. */
export interface OpenedCell {
  readonly text: string;
  /** Its formula, error or value. */
  readonly content: CellScalar;
}

/** An entry that is ready to be stored. */
export interface CellEntry {
  readonly address: Readonly<CellAddress>;
  readonly value: CellValue;
  /** One `set` for the cell, or one per selected cell for Ctrl+Enter. */
  readonly patches: DocumentOp[];
  readonly navigate: EditNavigate;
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
