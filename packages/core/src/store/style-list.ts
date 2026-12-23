import type { CellStore } from "@sheetwrite/wasm";

import type { WorkbookThemeColors } from "../types/document.js";
import type { PaintedStyle } from "../types/painted-style.js";
import type { Style } from "../types/style.js";

/** The place has no format of its own, so it shows that of its column. */
export const NOT_LISTED = 0;

type StyleCalls = Pick<
  CellStore,
  "styleNumber" | "changedStyles" | "stylesAsJson" | "paintedStylesAsJson"
>;

/**
 * The engine's list of styles. A number keeps its style while the workbook is open, so
 * each style crosses from the engine once.
 */
export class StyleList {
  readonly #engine: () => StyleCalls;
  readonly #styles = new Map<number, Style>();
  readonly #painted = new Map<number, PaintedStyle>();
  #theme: string | undefined;

  constructor(engine: () => StyleCalls) {
    this.#engine = engine;
  }

  /** The number of a cell's whole format. Throws where a property isn't valid. */
  numberOf(format: Style | undefined): number {
    return format === undefined ? NOT_LISTED : this.#engine().styleNumber(JSON.stringify(format));
  }

  /**
   * The numbers of what cells look like after `change`. `shown` is what each shows now:
   * its own number, or that of its column.
   */
  changed(shown: Uint32Array, change: Style): Uint32Array {
    return this.#engine().changedStyles(shown, JSON.stringify(change));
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

  /** Theme colors are worked out in the engine, so every painted style is asked for again. */
  setTheme(colors: WorkbookThemeColors | undefined): void {
    this.#theme = colors && JSON.stringify(colors);
    this.#painted.clear();
  }

  /** For another workbook, whose numbers mean other styles. */
  clear(): void {
    this.#styles.clear();
    this.#painted.clear();
  }
}
