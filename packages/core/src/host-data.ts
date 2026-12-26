// Cells that the host passes in, as columnar data or pages of a data source.
// The host says which columns' texts are numbers or dates, and the engine reads
// them all at once.

import { CellTexts } from "./cell-texts.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { COLUMN_HOLDS } from "./load-problems.js";
import { ENTRY_BOOLEAN, ENTRY_NUMBER, readColumnTexts } from "./number-texts.js";
import type { CellScalar, CellValue } from "./types/cell.js";
import type { DataColumnType, DataColumnTypes } from "./types/data.js";

/** A value of host data; a `{ kind: "literal" }` one is unwrapped. */
export type HostValue = CellScalar | Exclude<CellValue, { kind: "literal" }> | undefined;

/** What the host says about the texts of the column `key`. Refuses a word that isn't a type. */
export function hostColumnType(
  types: DataColumnTypes | undefined,
  key: string,
): DataColumnType | undefined {
  if (types === undefined || !Object.hasOwn(types, key)) return undefined;

  const type = types[key];
  if (type === undefined || Object.hasOwn(COLUMN_HOLDS, type)) return type;

  throw new SheetwriteError(
    "invalid-argument",
    "store",
    errorMessage(
      "data-column-type",
      `The column "${key}" has the type "${type}" in columnTypes. Use "number" or "date", or leave the column out to keep its texts`,
    ),
    { context: { column: key } },
  );
}

const MINUS = 0x2d;
const ZERO = 0x30;
const NINE = 0x39;

/**
 * The number of a text such as `-1234.50` or `1e-7`, which JavaScript reads to
 * the same bit as the engine, so it needn't get there. NaN for any other text.
 */
export function plainNumber(text: string): number {
  const first = text.charCodeAt(0);
  if (first !== MINUS && !(first >= ZERO && first <= NINE)) return Number.NaN;

  const number = Number(text);
  // `0x10` is a number in JavaScript only.
  const is_other_base = first === ZERO && /^0[a-z]/i.test(text);
  return Number.isFinite(number) && !is_other_base ? number + 0 : Number.NaN;
}

/** What a text is without its column's help: blank, a boolean or itself. */
function untyped_value(text: string): CellScalar {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  if (trimmed.length === 4 && trimmed.toUpperCase() === "TRUE") return true;
  if (trimmed.length === 5 && trimmed.toUpperCase() === "FALSE") return false;
  return text;
}

/** What one column's texts are, which the engine reads all at once. */
export class HostTexts {
  private readonly places: number[] = [];
  private readonly texts: string[] = [];
  /** The texts as given, of those that something surrounds. */
  private readonly originals = new Map<number, string>();

  constructor(private readonly type: DataColumnType | undefined) {}

  /** Takes the text of the cell at `place`, and gives its value when it needs no reading. */
  add(place: number, text: string): CellScalar | undefined {
    if (this.type === undefined) return untyped_value(text);

    const number = plainNumber(text);
    if (!Number.isNaN(number)) return number;

    // The engine leaves out spaces only, not a tab or a line break.
    const trimmed = text.trim();
    if (trimmed === "") return null;
    if (trimmed.length !== text.length) {
      const inner = plainNumber(trimmed);
      if (!Number.isNaN(inner)) return inner;

      this.originals.set(place, text);
    }

    this.places.push(place);
    this.texts.push(trimmed);
    return undefined;
  }

  /**
   * Gives `write` the value of each text that {@link add} kept, in that order.
   * One that doesn't fit the column stays text as given, also one that starts
   * with `=`: host data runs nothing.
   */
  read(write: (place: number, value: CellScalar) => void): void {
    const { places, texts, originals } = this;
    if (texts.length === 0) return;

    const read = readColumnTexts(CellTexts.from(texts), this.type === "date");
    for (let index = 0; index < places.length; index++) {
      const kind = read[2 * index];
      const number = read[2 * index + 1]!;
      const place = places[index]!;
      if (kind === ENTRY_NUMBER) write(place, number);
      else if (kind === ENTRY_BOOLEAN) write(place, number === 1);
      else write(place, originals.get(place) ?? texts[index]!);
    }
  }
}

/** Replaces the texts among `values`, the cells of one column of `type`, by what they are. */
export function readHostTexts(values: HostValue[], type: DataColumnType | undefined): void {
  const texts = new HostTexts(type);
  for (let place = 0; place < values.length; place++) {
    const value = values[place];
    if (typeof value === "string") values[place] = texts.add(place, value);
  }

  texts.read((place, value) => {
    values[place] = value;
  });
}
