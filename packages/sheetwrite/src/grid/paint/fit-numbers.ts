import type { Pen } from "#grid/paint/pen";
import { KIND_ERROR, KIND_NUMBER } from "#grid/paint/shown-cells";
import type { Look } from "#grid/paint/theme";
import type { Box } from "#grid/viewport";
import type { NumbersToShorten } from "#workbook/engine";

/** A cell with all that its picture needs. */
export interface PaintedCell {
  readonly box: Box;
  readonly look: Look;
  readonly kind: number;
  readonly text: string;
  readonly value: number;
  /** Only for a number in the format General, which Excel shortens. */
  readonly generalLocale: string | null;
}

export type ShortenNumbers = (asked: NumbersToShorten) => readonly string[];

/** The engine's text for a number that can't be shown, such as a date before 1900. */
const NOTHING_FITS = "#";
/** Excel counts the characters of a General number, and a minus sign as less than a digit. */
const MINUS_SIGN_PLACES = 0.75;

/**
 * A number must not lose digits at the edge of its cell, because what is left would be another
 * number. So a General number is shortened, and all others show `####`, as in Excel.
 */
export function fitNumbers(
  cells: PaintedCell[],
  pen: Pen,
  shortenNumbers: ShortenNumbers,
): PaintedCell[] {
  const asked: NumbersToShorten = { numbers: [], locales: [], places: [] };
  const shortened: number[] = [];

  for (const [index, cell] of cells.entries()) {
    const { kind, text, look, value, generalLocale } = cell;
    if (text === "" || (kind !== KIND_NUMBER && kind !== KIND_ERROR)) continue;

    const room = pen.roomIn(cell.box, look);
    // Hardly a sign is wider than high, so most numbers fit for sure, without being measured.
    if (text !== NOTHING_FITS && text.length * look.fontSize <= room) continue;

    if (generalLocale === null) {
      const isShown = text !== NOTHING_FITS && pen.widthOf(text, look) <= room;
      if (!isShown) cells[index] = { ...cell, text: hashes(pen, look, room) };
      continue;
    }

    const isNegative = value < 0;
    const digit = pen.widthOf("0", look);
    const places = Math.floor(room / digit - (isNegative ? MINUS_SIGN_PLACES : 0));
    if (text.length - (isNegative ? 1 : 0) <= places) continue;
    if (places < 1) {
      cells[index] = { ...cell, text: hashes(pen, look, room) };
      continue;
    }
    asked.numbers.push(value);
    asked.locales.push(generalLocale);
    asked.places.push(places);
    shortened.push(index);
  }

  if (shortened.length === 0) return cells;
  for (const [at, text] of shortenNumbers(asked).entries()) {
    const index = shortened[at]!;
    const cell = cells[index]!;
    const room = pen.roomIn(cell.box, cell.look);
    const isShown = text !== NOTHING_FITS;
    cells[index] = { ...cell, text: isShown ? text : hashes(pen, cell.look, room) };
  }
  return cells;
}

function hashes(pen: Pen, look: Look, room: number): string {
  return "#".repeat(Math.max(Math.floor(room / pen.widthOf("#", look)), 1));
}
