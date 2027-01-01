import type { Cell } from "#grid/state";
import type { Sheet } from "#workbook/workbook";

const LETTER_COUNT = 26;
const LETTER_A = 65;
const PLAIN_SHEET_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const LOOKS_LIKE_CELL = /^[A-Za-z]{1,3}[0-9]+$|^[Rr][0-9]*[Cc]?[0-9]*$|^[Cc][0-9]*$/;

export function columnName(column: number): string {
  const letter = String.fromCharCode(LETTER_A + (column % LETTER_COUNT));
  return column < LETTER_COUNT
    ? letter
    : columnName(Math.floor(column / LETTER_COUNT) - 1) + letter;
}

export function cellName({ row, column }: Cell): string {
  return columnName(column) + (row + 1);
}

/** Such as `Data!B2` or `'My sheet'!B2`. */
export function cellOnSheet({ name }: Sheet, cell: Cell): string {
  const isPlain = PLAIN_SHEET_NAME.test(name) && !LOOKS_LIKE_CELL.test(name);
  return `${isPlain ? name : `'${name.replaceAll("'", "''")}'`}!${cellName(cell)}`;
}
