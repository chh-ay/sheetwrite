import { getEngine } from "./engine.js";
import type { Column } from "./types/cell.js";
import type { NumberFormat, Style } from "./types/style.js";

/** The code of a number format, also of one that a file gives by its number. */
export function formatCode(format: NumberFormat | undefined): string | undefined {
  if (format === undefined || "code" in format) return format?.code;
  return getEngine().builtInFormatCode(format.builtIn);
}

/** Whether cells without a format of their own look the same in both columns. */
export function columnsLookAlike(left: Column, right: Column): boolean {
  return left.cellStyle === right.cellStyle && left.numberFormat === right.numberFormat;
}

/** The whole format that a cell shows: its own one, else its column's. */
export function shownFormat(own: Style | null, column: Column | undefined): Style {
  if (own !== null || column === undefined) return own ?? {};

  const { cellStyle: style, numberFormat: code } = column;
  return code === undefined ? { ...style } : { ...style, numberFormat: { code } };
}
