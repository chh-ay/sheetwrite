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
  /** Of a merged cell: only its borders at the outside are drawn. */
  readonly isCovered: boolean;
}

export type ShortenNumbers = (asked: NumbersToShorten) => readonly string[] | null;

/** The engine's text for a number that can't be shown, such as a date before 1900. */
const NOTHING_FITS = "#";
/** Excel counts the characters of a General number, and a minus sign as less than a digit. */
const MINUS_SIGN_PLACES = 0.75;

/**
 * A number must not lose digits at the edge of its cell, because what is left would be another
 * number. So a General number is shortened, and all others show `####`, as in Excel. `null` when
 * the engine has stopped.
 */
export function fitNumbers(
  cells: PaintedCell[],
  pen: Pen,
  shortenNumbers: ShortenNumbers,
): PaintedCell[] | null {
  let tight: { readonly index: number; readonly places: number }[] = [];
  const fillWithHashes = (index: number): void => {
    const cell = cells[index]!;
    const room = pen.roomIn(cell.box, cell.look);
    const count = Math.max(Math.floor(room / pen.widthOf("#", cell.look)), 1);
    cells[index] = { ...cell, text: "#".repeat(count) };
  };

  for (const [index, cell] of cells.entries()) {
    const { kind, text, look, value, generalLocale } = cell;
    if (text === "" || (kind !== KIND_NUMBER && kind !== KIND_ERROR)) continue;

    const room = pen.roomIn(cell.box, look);
    // Hardly a sign is wider than high, so most numbers fit for sure, without being measured.
    if (text !== NOTHING_FITS && text.length * look.fontSize <= room) continue;

    if (generalLocale === null) {
      if (text === NOTHING_FITS || pen.widthOf(text, look) > room) fillWithHashes(index);
      continue;
    }

    const isNegative = value < 0;
    const length = text.length - (isNegative ? 1 : 0);
    const places = Math.floor(room / pen.widthOf("0", look) - (isNegative ? MINUS_SIGN_PLACES : 0));
    if (length <= places && pen.widthOf(text, look) <= room) continue;
    tight.push({ index, places: Math.min(places, length - 1) });
  }

  while (tight.length > 0) {
    const asked = tight.filter(({ places }) => places > 0);
    for (const { index, places } of tight) if (places < 1) fillWithHashes(index);

    const texts = shortenNumbers({
      numbers: asked.map(({ index }) => cells[index]!.value),
      locales: asked.map(({ index }) => cells[index]!.generalLocale ?? ""),
      places: asked.map(({ places }) => places),
    });
    if (!texts) return null;

    // In some fonts another digit is wider than 0, or the sign than usual.
    tight = asked.flatMap(({ index, places }, at) => {
      const cell = { ...cells[index]!, text: texts[at]! };
      const isShown = cell.text !== NOTHING_FITS;
      if (isShown && pen.widthOf(cell.text, cell.look) > pen.roomIn(cell.box, cell.look)) {
        return [{ index, places: places - 1 }];
      }
      if (isShown) cells[index] = cell;
      else fillWithHashes(index);
      return [];
    });
  }
  return cells;
}
