import type { Column } from "../types/cell.js";
import type { PaintedStyle } from "../types/painted-style.js";
import type { Style } from "../types/style.js";
import { NOT_LISTED, type StyleList } from "./style-list.js";

/** The styles of one window's cells: each cell has a place in a short list of numbers. */
export class WindowStyles {
  /** One place per cell, row by row. */
  readonly places: Uint32Array;
  readonly #list: StyleList;
  readonly #numbers: number[];
  readonly #place_of = new Map<number, number>();
  readonly #changed = new Map<string, Map<number, number>>();

  /** `places` and `numbers` are what the engine read: numbers of the cells' own formats. */
  constructor(
    list: StyleList,
    places: Uint32Array,
    numbers: Uint32Array,
    columns: readonly (Column | undefined)[],
  ) {
    this.#list = list;
    this.places = places;
    this.#numbers = Array.from(numbers);
    for (const [place, number] of this.#numbers.entries()) this.#place_of.set(number, place);
    this.#show_columns(columns);
  }

  /**
   * Lays `change` over what `cell` shows. The same `key` has to mean the same change;
   * each pair of a style and a change is worked out once.
   */
  change(cell: number, key: string, change: Style): void {
    let places = this.#changed.get(key);
    if (places === undefined) this.#changed.set(key, (places = new Map()));

    const before = this.places[cell]!;
    let after = places.get(before);
    if (after === undefined) {
      const shown = Uint32Array.of(this.#numbers[before]!);
      after = this.#place(this.#list.changed(shown, change)[0]!);
      places.set(before, after);
    }
    this.places[cell] = after;
  }

  /** The numbers that `places` point to. */
  get numbers(): readonly number[] {
    return this.#numbers;
  }

  /** The looks that `places` point to. The list is new, so more can be added to it. */
  painted(): PaintedStyle[] {
    return this.#list.painted(Uint32Array.from(this.#numbers));
  }

  /** A cell without a format of its own shows that of its column. */
  #show_columns(columns: readonly (Column | undefined)[]): void {
    const unlisted = this.#place_of.get(NOT_LISTED);
    if (unlisted === undefined) return;

    const shown = columns.map((column) => this.#place(this.#list.ofColumn(column)));
    if (shown.every((place) => place === unlisted)) return;

    for (const [cell, place] of this.places.entries()) {
      if (place === unlisted) this.places[cell] = shown[cell % columns.length]!;
    }
  }

  #place(number: number): number {
    const known = this.#place_of.get(number);
    if (known !== undefined) return known;

    const place = this.#numbers.push(number) - 1;
    this.#place_of.set(number, place);
    return place;
  }
}
