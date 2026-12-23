import { availableEngine } from "./engine.js";
import type { Column } from "./types/cell.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { NumberFormat, Style } from "./types/style.js";

/** What a cell shows that nothing gives a format, in a workbook without a plain style of its own. */
export const PLAIN_LOOK: PaintedStyle = Object.freeze({ verticalAlign: "bottom" });

/** The code of a number format, also of one that a file gives by its number. */
export function formatCode(format: NumberFormat | undefined): string | undefined {
  if (format === undefined || "code" in format) return format?.code;
  return availableEngine().builtInFormatCode(format.builtIn);
}

/** Whether cells without a format of their own look the same in both columns. */
export function columnsLookAlike(left: Column, right: Column): boolean {
  return left.cellStyle === right.cellStyle && left.numberFormat === right.numberFormat;
}

/** The whole format that a cell shows: its own one, else its column's, else the workbook's `plain` one. */
export function shownFormat(
  own: Style | null,
  column: Column | undefined,
  plain: Style | undefined,
): Style {
  if (own !== null) return own;

  const style = column?.cellStyle ?? plain;
  const code = column?.numberFormat;
  return code === undefined ? { ...style } : { ...style, numberFormat: { code } };
}

/** The code of the number format that a cell shows. */
export function shownNumberFormat(
  own: Style | null,
  column: Column | undefined,
): string | undefined {
  return own === null ? column?.numberFormat : formatCode(own.numberFormat);
}
