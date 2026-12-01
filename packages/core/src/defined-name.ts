// Excel's rule for defined and table names, which the store, the name box and
// Name Manager share. A name starts with a letter, `_` or `\`, goes on with
// letters, digits, `_`, `.` and `\`, holds at most 255 characters, and is not
// a cell reference within Excel's sheet: an A1 reference up to XFD1048576, or
// an R1C1 one, including the `R` and `C` shorthands. `Sales2026` is a name, as
// column SALES is past XFD; `XFD1` is not, but `XFE1` is.

/** The rows of an Excel sheet, so its last row is 1,048,576. */
export const EXCEL_ROWS = 1_048_576;

/** The columns of an Excel sheet, so its last column is XFD. */
export const EXCEL_COLUMNS = 16_384;

/** The longest name Excel accepts. */
const MAX_NAME_LENGTH = 255;

const NAME_CHARACTERS = /^[\p{L}_\\][\p{L}\p{N}_.\\]*$/u;
const A1_CELL = /^([A-Za-z]{1,3})(\d+)$/;
const R1C1_CELL = /^(?:R(\d*))?(?:C(\d*))?$/i;

/**
 * The zero-based index of the column `letters` names, in either case (`A` is
 * 0, `xfd` 16,383); -1 for a column past XFD.
 */
export function excelColumnIndex(letters: string): number {
  let col = 0;
  for (const letter of letters.toUpperCase()) col = col * 26 + letter.charCodeAt(0) - 64;
  return col <= EXCEL_COLUMNS ? col - 1 : -1;
}

/** Whether `digits` is empty or a number from 1 to `max`, as an R1C1 row or column is. */
function r1c1_part(digits: string | undefined, max: number): boolean {
  if (digits === undefined || digits === "") return true;
  const value = Number(digits);
  return value >= 1 && value <= max;
}

/**
 * Whether `text` is a cell reference on an Excel sheet, which no name may be:
 * an A1 cell up to `XFD1048576`, or an R1C1 one (`R2C3`, `RC`, `R`, `C`).
 */
export function isExcelCellReference(text: string): boolean {
  const a1 = A1_CELL.exec(text);
  if (a1 !== null) {
    const row = Number(a1[2]);
    if (row >= 1 && row <= EXCEL_ROWS && excelColumnIndex(a1[1] ?? "") >= 0) return true;
  }
  const r1c1 = R1C1_CELL.exec(text);
  return (
    text !== "" &&
    r1c1 !== null &&
    r1c1_part(r1c1[1], EXCEL_ROWS) &&
    r1c1_part(r1c1[2], EXCEL_COLUMNS)
  );
}

/**
 * Whether Excel accepts `name` as a defined or table name. See Microsoft's
 * "Define and use names in formulas":
 * https://support.microsoft.com/office/4d0f13ac-53b7-422e-afd2-abd7ff379c64
 *
 * @param name - The name to check, such as `Sales2026`.
 * @returns False for a name with other characters, past 255 characters, a
 *   cell reference within the sheet's limits, or `TRUE` or `FALSE`.
 */
export function isExcelName(name: string): boolean {
  return (
    name.length <= MAX_NAME_LENGTH &&
    NAME_CHARACTERS.test(name) &&
    !isExcelCellReference(name) &&
    !/^(TRUE|FALSE)$/i.test(name)
  );
}

/** The names Sheetwrite 0.7 kept: letters, digits and `_`, but not letters then digits only. */
const VERSION_07_NAME = /^[\p{L}_][\p{L}\p{N}_]*$/u;
const LETTERS_THEN_DIGITS = /^[A-Za-z]+\d+$/;

/**
 * Whether the store keeps `name` in a document: a name Excel accepts
 * ({@link isExcelName}), or one Sheetwrite 0.7 accepted, such as `R`, `RC` or
 * a name past 255 characters, so a saved document still loads, and its
 * names still undo, redo and sync. The name box and Name Manager define only
 * names Excel accepts.
 *
 * @param name - A defined name from a document or an operation.
 */
export function isStoredName(name: string): boolean {
  return (
    isExcelName(name) ||
    (VERSION_07_NAME.test(name) && !LETTERS_THEN_DIGITS.test(name) && !/^(TRUE|FALSE)$/i.test(name))
  );
}
