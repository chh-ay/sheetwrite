import type { CellStore } from "@sheetwrite/wasm";

import { shownFormat } from "../cell-look.js";
import { getEngine } from "../engine.js";
import type { Column } from "../types/cell.js";
import type { WorkbookThemeColors } from "../types/document.js";
import type { PaintedStyle } from "../types/painted-style.js";
import type { Style } from "../types/style.js";

/** The place has no format of its own, so it shows that of its column. */
export const NOT_LISTED = 0;
/** The place has a format of its own, and it is the workbook's plain one. */
const PLAIN = 1;

/** What a linked cell shows over its column's format while it has none of its own. */
export const LINK_STYLE: Style = { font: { color: "#0563c1", underline: "single" } };

/** Texts of formats whose numbers are kept. */
const KNOWN_TEXTS_MAX = 4_096;

/** The order in which the engine takes the colors of a theme. */
const THEME_ORDER = [
  "dark1",
  "light1",
  "dark2",
  "light2",
  "accent1",
  "accent2",
  "accent3",
  "accent4",
  "accent5",
  "accent6",
  "hyperlink",
  "followedHyperlink",
] as const satisfies readonly (keyof WorkbookThemeColors)[];

/** A column's number, for as long as the column has these two. */
interface ColumnNumber {
  readonly style: Style | undefined;
  readonly code: string | undefined;
  readonly number: number;
}

type StyleCalls = Pick<
  CellStore,
  "styleNumber" | "changedStyles" | "stylesAsJson" | "paintedStylesAsJson" | "setPlainStyle"
>;

/**
 * The engine's list of styles. A number keeps its style while the workbook is open, so
 * each style crosses from the engine once.
 */
export class StyleList {
  readonly #engine: () => StyleCalls;
  readonly #styles = new Map<number, Style>();
  readonly #painted = new Map<number, PaintedStyle>();
  readonly #numbers_by_text = new Map<string, number>();
  /** The number after a change, by the change as JSON and the number before. */
  readonly #after = new Map<string, Map<number, number>>();
  #columns = new WeakMap<Column, ColumnNumber>();
  #headers = new WeakMap<Style, number>();
  /** The twelve colors as numbers; without any, the engine takes Excel's Office theme. */
  #theme = new Uint32Array();
  #plain: Style | undefined;
  /** The highest number so far. */
  #last = PLAIN;

  constructor(engine: () => StyleCalls) {
    this.#engine = engine;
  }

  /** The number of a cell's whole format. Throws where a property isn't valid. */
  numberOf(format: Style | null | undefined): number {
    if (format == null) return NOT_LISTED;

    // A document has a format for each cell, and few different ones.
    const text = JSON.stringify(format);
    const known = this.#numbers_by_text.get(text);
    if (known !== undefined) return known;

    const number = this.#given(this.#engine().styleNumber(text));
    if (this.#numbers_by_text.size < KNOWN_TEXTS_MAX) this.#numbers_by_text.set(text, number);
    return number;
  }

  /** How the header of `column` looks, when it isn't the usual bold and centered one. */
  headerLook({ headerStyle: style }: Column): PaintedStyle | undefined {
    if (style === undefined) return undefined;

    let number = this.#headers.get(style);
    if (number === undefined) {
      const usual = this.numberOf({ font: { bold: true }, alignment: { horizontal: "center" } });
      number = this.changed(Uint32Array.of(usual), style)[0]!;
      this.#headers.set(style, number);
    }
    return this.painted(Uint32Array.of(number))[0];
  }

  /** What to store in a cell of `column`: a plain cell needs no format where the column has none. */
  stored(number: number, column: Column | undefined): number {
    return number === PLAIN && this.ofColumn(column) === NOT_LISTED ? NOT_LISTED : number;
  }

  /** What the cells of `column` show that have no format of their own. */
  ofColumn(column: Column | undefined): number {
    if (column === undefined) return NOT_LISTED;

    const { cellStyle: style, numberFormat: code } = column;
    if (style === undefined && code === undefined) return NOT_LISTED;

    const known = this.#columns.get(column);
    if (known?.style === style && known?.code === code) return known?.number ?? NOT_LISTED;

    const number = this.numberOf(shownFormat(null, column, this.#plain));
    this.#columns.set(column, { style, code, number });
    return number;
  }

  /**
   * The numbers of what cells look like after `change`. `shown` is what each shows now:
   * its own number, or that of its column.
   */
  changed(shown: Uint32Array, change: Style): Uint32Array {
    // Edits often make the same change one cell after the other.
    const text = JSON.stringify(change);
    const after = this.#after.get(text) ?? new Map<number, number>();
    const missing = shown.filter((number) => !after.has(number));
    if (missing.length > 0) {
      const changed = this.#engine().changedStyles(missing, text);
      for (const [place, number] of changed.entries())
        after.set(missing[place]!, this.#given(number));
      if (this.#after.size < KNOWN_TEXTS_MAX) this.#after.set(text, after);
    }
    return shown.map((number) => after.get(number)!);
  }

  /** Whether `change` gives a plain cell a format. One that only takes something away doesn't. */
  formatsPlainCells(change: Style): boolean {
    return this.changed(Uint32Array.of(PLAIN), change)[0] !== PLAIN;
  }

  /** The format that a cell has of its own. */
  own(number: number): Style | null {
    return number === NOT_LISTED ? null : this.get(number);
  }

  /** Every style by its number, the plain one for {@link NOT_LISTED}. */
  all(): Style[] {
    return JSON.parse(this.#engine().stylesAsJson(this.#numbers()));
  }

  allPainted(): PaintedStyle[] {
    return this.painted(this.#numbers());
  }

  /** How many numbers there are, {@link NOT_LISTED} included. */
  get size(): number {
    return this.#last + 1;
  }

  get(number: number): Style {
    const known = this.#styles.get(number);
    if (known !== undefined) return known;

    const [style = {}]: Style[] = JSON.parse(this.#engine().stylesAsJson([number]));
    this.#styles.set(number, style);
    return style;
  }

  /** What the painters read, in the order of `numbers`. Asks once for all new ones. */
  painted(numbers: Uint32Array): PaintedStyle[] {
    const missing = [...new Set(numbers)].filter((number) => !this.#painted.has(number));
    if (missing.length > 0) {
      const json = this.#engine().paintedStylesAsJson(missing, this.#theme);
      const styles: PaintedStyle[] = JSON.parse(json);
      for (const [place, style] of styles.entries()) this.#painted.set(missing[place]!, style);
    }

    return Array.from(numbers, (number) => this.#painted.get(number)!);
  }

  /** What a cell with this format looks like. The format gets no number. */
  lookOf(format: Style): PaintedStyle {
    return JSON.parse(getEngine().styleLook(JSON.stringify(format), this.#theme));
  }

  /** What cells show that nothing gives a format. For a new workbook, before its cells. */
  setPlain(style: Style | undefined): void {
    this.#plain = style;
    this.#after.clear();
    if (style !== undefined) this.#engine().setPlainStyle(JSON.stringify(style));
  }

  /** Theme colors are worked out in the engine, so every painted style is asked for again. */
  setTheme(colors: WorkbookThemeColors | undefined): void {
    this.#theme = Uint32Array.from(colors ? THEME_ORDER : [], (name) =>
      Number.parseInt(colors?.[name].slice(1) ?? "", 16),
    );
    this.#painted.clear();
  }

  /** The whole format behind each look of a painted window. */
  behind(window: { styleNumbers?: readonly number[]; styles?: readonly PaintedStyle[] }): Style[] {
    const { styleNumbers: numbers = [], styles = [] } = window;
    const looks = this.painted(Uint32Array.from(numbers));
    return numbers.map((number, place) => {
      const format = this.get(number);
      // A color scale draws a fill that no format has.
      const drawn = styles[place]?.backgroundColor;
      const is_drawn = drawn !== undefined && drawn !== looks[place]?.backgroundColor;
      return is_drawn ? { ...format, fill: { solid: drawn } } : format;
    });
  }

  /** A style from outside; null when it isn't valid. */
  checked(value: unknown): Style | null {
    if (typeof value !== "object" || value === null) return null;
    try {
      return this.get(this.numberOf(value));
    } catch {
      return null;
    }
  }

  /** For another workbook, whose numbers mean other styles. */
  clear(): void {
    this.#styles.clear();
    this.#painted.clear();
    this.#numbers_by_text.clear();
    this.#after.clear();
    this.#columns = new WeakMap();
    this.#headers = new WeakMap();
    this.#last = PLAIN;
  }

  #numbers(): Uint32Array {
    return Uint32Array.from({ length: this.size }, (_, number) => number);
  }

  #given(number: number): number {
    this.#last = Math.max(this.#last, number);
    return number;
  }
}
