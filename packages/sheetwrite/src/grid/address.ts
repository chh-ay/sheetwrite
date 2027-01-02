import type { Area } from "#grid/selection";
import type { Cell } from "#grid/state";
import type { Sheet } from "#workbook/sheet";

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

/** Such as `B2`, `B2:C3`, `C:D` or `2:4`. */
export function areaName({ first, last, whole }: Area): string {
  if (whole === "rows") return `${first.row + 1}:${last.row + 1}`;
  if (whole === "columns") return `${columnName(first.column)}:${columnName(last.column)}`;

  const names = [cellName(first), cellName(last)];
  return names[0] === names[1] ? cellName(first) : names.join(":");
}

/** Of an area of cells such as `C3:D5`, as the engine names merged cells. */
export function areaWithName(name: string): Area {
  const [first, last = first] = name.split(":").map((cell) => {
    const [, letters = "", row = ""] = /^([A-Z]+)(\d+)$/.exec(cell) ?? [];
    if (letters === "") throw new Error(`${name} names no area of cells.`);
    const column = [...letters].reduce(
      (count, letter) => count * LETTER_COUNT + letter.charCodeAt(0) - LETTER_A + 1,
      0,
    );
    return { row: Number(row) - 1, column: column - 1 };
  });
  return { first: first!, last: last!, whole: null };
}

/** Such as `B2:C3,E:E`. */
export function areasName(areas: readonly Area[]): string {
  return areas.map(areaName).join(",");
}

/** Such as `Data!B2` or `'My sheet'!B2:C3,E:E`. */
export function onSheet({ name }: Sheet, cells: string): string {
  const isPlain = PLAIN_SHEET_NAME.test(name) && !LOOKS_LIKE_CELL.test(name);
  return `${isPlain ? name : `'${name.replaceAll("'", "''")}'`}!${cells}`;
}
