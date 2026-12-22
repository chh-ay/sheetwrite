// What a number format code shows, read from the code alone. It is a module
// of its own, with no imports, so a lazy dialog that asks (the Sort dialog's
// Order names) does not bring General's date parsing into its chunk.

/** Excel's explicit "no format" code; a cell can carry it to opt out of its column's format. */
const GENERAL_CODE = /^general$/i;

/**
 * Whether `format` shows a number in Excel's General format: no code,
 * `General`, or the Text format `@`, which shows a number as General does.
 */
export function isGeneralCode(format: string | undefined): boolean {
  return !format || format === "@" || GENERAL_CODE.test(format);
}

/**
 * Whether a number format shows a date (day or year parts), only a time, or
 * neither (`#`, `0` and `?` show numbers).
 */
export function numberFormatDateKind(format: string | undefined): "date" | "time" | null {
  if (format === undefined) return null;
  const visible = format.replace(/"[^"]*"|\[[^\]]*\]|\\./g, "");
  if (/[#0?]/.test(visible)) return null;
  if (/[dy]/i.test(visible)) return "date";
  return /[hs]/i.test(visible) || /\[[hms]+\]/i.test(format) ? "time" : null;
}
