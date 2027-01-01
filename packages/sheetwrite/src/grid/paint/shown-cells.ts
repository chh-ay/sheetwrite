import { type Area, areaBetween } from "#grid/selection";

const HEADER_NUMBERS = 8;
const WORD_BYTES = Uint32Array.BYTES_PER_ELEMENT;
const NUMBERS_PER_MERGE = 5;
/** Rust counts a byte order mark, too, so it must not disappear in front of the texts. */
const decoder = new TextDecoder("utf-8", { ignoreBOM: true });

/** Kinds of a cell, in `view`'s answer and in a packed block. */
export const KIND_BLANK = 0;
export const KIND_NUMBER = 1;
export const KIND_TEXT = 2;
export const KIND_BOOLEAN = 3;
export const KIND_ERROR = 4;
export const KIND_WAITING = 5;

export interface ShownMerge {
  readonly area: Area;
  /** The place of its first cell, which can lie outside of the part. */
  readonly firstCell: number;
}

/** The cells of one part, row by row, in the layout of crates/wasm/src/view.rs. */
export class ShownCells {
  /** Those with a cell in the part. */
  readonly merges: readonly ShownMerge[];
  readonly #textEnds: Uint32Array;
  readonly #lookPlaces: Uint32Array;
  readonly #kinds: Uint8Array;
  readonly #sectionColors: Uint8Array;
  /** The cells' texts, then the looks as JSON, then the locales. */
  readonly #texts: string;
  readonly #looks: readonly string[];
  readonly #values: Float64Array;
  /** Of numbers in the format General: the place of their locale plus one. */
  readonly #generalLocales: Uint16Array;
  readonly #locales: readonly string[];

  private constructor(packed: Uint8Array, start: number) {
    const at = packed.byteOffset + start;
    const header = new Uint32Array(packed.buffer, at, HEADER_NUMBERS);
    const [, cells = 0, merges = 0, looks = 0, locales = 0, unknownLocales = 0] = header;
    const [cellTextsLength = 0, textBytes = 0] = header.subarray(6);

    const valuesAt = at + HEADER_NUMBERS * WORD_BYTES;
    const endsAt = valuesAt + cells * Float64Array.BYTES_PER_ELEMENT;
    const placesAt = endsAt + cells * WORD_BYTES;
    const lengthsAt = placesAt + (cells + merges * NUMBERS_PER_MERGE) * WORD_BYTES;
    const localesAt = lengthsAt + (looks + locales + unknownLocales) * WORD_BYTES;
    const kindsAt = localesAt + cells * Uint16Array.BYTES_PER_ELEMENT;
    const colorsAt = kindsAt + cells;
    const textsAt = colorsAt + cells;

    this.#values = new Float64Array(packed.buffer, valuesAt, cells);
    this.#generalLocales = new Uint16Array(packed.buffer, localesAt, cells);
    this.#textEnds = new Uint32Array(packed.buffer, endsAt, cells);
    this.#lookPlaces = new Uint32Array(packed.buffer, placesAt, cells);
    this.#kinds = new Uint8Array(packed.buffer, kindsAt, cells);
    this.#sectionColors = new Uint8Array(packed.buffer, colorsAt, cells);
    this.#texts = decoder.decode(new Uint8Array(packed.buffer, textsAt, textBytes));
    this.merges = Array.from({ length: merges }, (_, index) => {
      const mergeAt = placesAt + (cells + index * NUMBERS_PER_MERGE) * WORD_BYTES;
      const numbers = new Uint32Array(packed.buffer, mergeAt, NUMBERS_PER_MERGE);
      const [row = 0, column = 0, lastRow = 0, lastColumn = 0, firstCell = 0] = numbers;
      const last = { row: lastRow, column: lastColumn };
      return { area: areaBetween({ row, column }, last, null), firstCell };
    });

    let end = cellTextsLength;
    const lengths = new Uint32Array(packed.buffer, lengthsAt, looks + locales);
    const named = Array.from(lengths, (length) => {
      end += length;
      return this.#texts.slice(end - length, end);
    });
    this.#looks = named.slice(0, looks);
    this.#locales = named.slice(looks);
  }

  /** One for each part that `view` was asked for. */
  static read(packed: Uint8Array): ShownCells[] {
    const parts: ShownCells[] = [];
    const sizes = new DataView(packed.buffer, packed.byteOffset, packed.byteLength);
    for (let start = 0; start < packed.byteLength; start += sizes.getUint32(start, true)) {
      parts.push(new ShownCells(packed, start));
    }
    return parts;
  }

  textAt(index: number): string {
    return this.#texts.slice(index === 0 ? 0 : this.#textEnds[index - 1], this.#textEnds[index]);
  }

  kindAt(index: number): number {
    return this.#kinds[index] ?? 0;
  }

  /** 1 to 56, or 0 for none. */
  sectionColorAt(index: number): number {
    return this.#sectionColors[index] ?? 0;
  }

  /** 0 for a cell that holds no number. */
  valueAt(index: number): number {
    return this.#values[index] ?? 0;
  }

  /** `null` for a cell that shows no number in the format General. */
  generalLocaleAt(index: number): string | null {
    const place = this.#generalLocales[index];
    return place ? (this.#locales[place - 1] ?? "") : null;
  }

  /** As JSON, which also names the look in a cache: its place holds only for this part. */
  lookAt(index: number): string {
    return this.#looks[this.#lookPlaces[index] ?? 0] ?? "{}";
  }
}
