import type { Column } from "./types/cell.js";
import type { Style } from "./types/style.js";

/** The whole format that a cell shows: its own one, else its column's. */
export function shownFormat(own: Style | null, column: Column | undefined): Style {
  if (own !== null || column === undefined) return own ?? {};

  const { cellStyle: style, numberFormat: code } = column;
  return code === undefined ? { ...style } : { ...style, numberFormat: { code } };
}
