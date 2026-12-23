import type { CellStyle } from "./types/cell.js";
import type { ResourceOwnerBytes } from "./types/store.js";

const EMPTY: CellStyle = {};

/**
 * Interning key covering every `CellStyle` field: a field left out would make
 * two styles that differ only in it share one id. The number format is
 * JSON-quoted because format codes may contain `|`.
 */
export function styleKey(style: CellStyle): string {
  const border = style.border ? JSON.stringify(style.border) : "";
  const number_format = style.numberFormat === undefined ? "" : JSON.stringify(style.numberFormat);
  const gradient = style.gradientFill ? JSON.stringify(style.gradientFill) : "";
  const underline = style.underline === true ? 1 : style.underline || 0;
  return `${style.bold ? 1 : 0}|${style.italic ? 1 : 0}|${underline}|${
    style.strikethrough ? 1 : 0
  }|${style.fontSize ?? ""}|${style.fontFamily ?? ""}|${style.color ?? ""}|${
    style.backgroundColor ?? ""
  }|${style.patternStyle ?? ""}|${style.patternColor ?? ""}|${gradient}|${style.align ?? ""}|${
    style.verticalAlign ?? ""
  }|${style.indent || ""}|${style.wrap ? 1 : 0}|${style.shrinkToFit ? 1 : 0}|${
    style.textRotation || ""
  }|${number_format}|${border}|${style.ignoresColumn ? 1 : 0}`;
}

const EMPTY_KEY = styleKey(EMPTY);

/** Whether the style differs from an unformatted cell's: "No Fill" or bold off sets nothing. */
export function setsFormat(style: CellStyle): boolean {
  return styleKey(style) !== EMPTY_KEY;
}

/**
 * Interns `CellStyle` objects to dense `u32` ids. The store keeps only the id
 * per cell (in WASM memory); this small dictionary holds the actual objects on
 * the JS side. Id `0` is always the empty/default style.
 */
export class StyleDictionary {
  private readonly styles: CellStyle[] = [EMPTY];
  private readonly lookup = new Map<string, number>();

  intern(style: CellStyle | undefined): number {
    if (!style) return 0;
    const key = styleKey(style);
    if (key === EMPTY_KEY) return 0;
    const existing = this.lookup.get(key);
    if (existing !== undefined) return existing;
    const id = this.styles.length;
    this.styles.push(style);
    this.lookup.set(key, id);
    return id;
  }

  get(id: number): CellStyle {
    return this.styles[id] ?? EMPTY;
  }

  get table(): readonly CellStyle[] {
    return this.styles;
  }

  resourceOwners(): ResourceOwnerBytes[] {
    let key_bytes = 0;
    for (const key of this.lookup.keys()) key_bytes += key.length * 2;
    return [
      {
        owner: "js.style-dictionary.values",
        logicalBytes: 0,
        allocatedBytes: 0,
        entries: this.styles.length,
        measurement: "entry-count-only",
      },
      {
        owner: "js.style-dictionary.keys",
        logicalBytes: key_bytes,
        allocatedBytes: key_bytes,
        entries: this.lookup.size,
        measurement: "utf16-upper-bound",
      },
    ];
  }

  clear(): void {
    this.styles.length = 1;
    this.lookup.clear();
  }
}
