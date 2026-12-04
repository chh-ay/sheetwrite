import type { CellErrorCode } from "./types/cell.js";

/**
 * Excel's error constants that a user can type into a cell, where they are
 * error values, not text. Excel's newer errors, such as `#SPILL!` and
 * `#CALC!`, are not among them: typed, they stay text.
 */
export const CELL_ERROR_CODES: readonly CellErrorCode[] = [
  "#NULL!",
  "#DIV/0!",
  "#VALUE!",
  "#REF!",
  "#NAME?",
  "#NUM!",
  "#N/A",
];

const HASH_CODE_UNIT = 0x23;

/**
 * The error constant that `text` is, in any letter case, as Excel accepts
 * `#n/a` for `#N/A`; null for any other text.
 *
 * @param text - The whole entry, already trimmed.
 */
export function cellErrorCode(text: string): CellErrorCode | null {
  if (text.charCodeAt(0) !== HASH_CODE_UNIT) return null;
  const upper = text.toUpperCase();
  return CELL_ERROR_CODES.find((code) => code === upper) ?? null;
}
