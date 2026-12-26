// Whether a number format is General, read from the code alone. The engine
// answers every other question about a code (`number-texts.ts`).

/** Excel's explicit "no format" code; a cell can carry it to opt out of its column's format. */
const GENERAL_CODE = /^general$/i;

/**
 * Whether `format` shows a number in Excel's General format: no code,
 * `General`, or the Text format `@`, which shows a number as General does.
 */
export function isGeneralCode(format: string | undefined): boolean {
  return !format || format === "@" || GENERAL_CODE.test(format);
}
