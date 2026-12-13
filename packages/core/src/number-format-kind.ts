// What a number format code shows, read from the code alone. It is a module
// of its own, with no imports, so a lazy dialog that asks (the Sort dialog's
// Order names) does not bring General's date parsing into its chunk.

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
