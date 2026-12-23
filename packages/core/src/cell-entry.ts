// What an entry in the cell editor makes of its cell: the value, and the
// number format when the cell had none.

import { cellEditText, type ParsedEntry, parseCellEntry } from "./cell-input.js";
import type { CellFormat, CellScalar, CellStyle, CellValue, Column } from "./types/cell.js";

/** What a cell held when its editor opened, and the text it opened with. */
export interface OpenedCell {
  readonly text: string;
  /** Its formula, error or value. */
  readonly content: CellScalar;
}

/** A cell's effective number format: its own, then its column's. */
export function cellNumberFormat(style: CellStyle, column: Column | undefined): string | undefined {
  return style.numberFormat ?? column?.cellStyle?.numberFormat ?? column?.numberFormat;
}

/**
 * What `input` makes in a cell of `column`. The text the editor `opened` with
 * keeps the cell's number, of which a text has only 15 digits.
 */
export function typedEntry(
  input: string,
  style: CellStyle,
  column: Column | undefined,
  opened: OpenedCell | undefined,
): ParsedEntry {
  if (input === opened?.text && typeof opened.content === "number") {
    return { value: { kind: "literal", value: opened.content } };
  }

  return parseCellEntry(
    input,
    column?.type ?? "text",
    cellNumberFormat(style, column),
    column?.numberLocale,
  );
}

/**
 * The style an entry stores: the cell's own `style`, in `entryFormat` when
 * its format is General.
 */
export function entryStyle(
  style: CellStyle,
  column: Column | undefined,
  entryFormat: string | undefined,
): CellStyle {
  if (entryFormat === undefined) return style;

  const current = cellNumberFormat(style, column);
  return current === undefined || current === "General"
    ? { ...style, numberFormat: entryFormat }
    : style;
}

/** The text that enters `value` in a cell of `type`. */
export function entryText(
  value: CellValue,
  type: CellFormat,
  numberFormat: string | undefined,
  locale: string | undefined,
): string {
  if (value.kind === "formula") return value.src;
  if (value.kind === "error") return value.error;
  return value.kind === "literal" ? cellEditText(value.value, type, numberFormat, locale) : "";
}
