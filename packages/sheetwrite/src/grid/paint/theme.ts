import { SECTION_COLORS } from "#grid/paint/section-colors";

/** What the canvas takes from the page's CSS. */
export interface Theme {
  readonly background: string;
  readonly text: string;
  readonly line: string;
  readonly headerBackground: string;
  readonly headerText: string;
  readonly selectionBorder: string;
  readonly selectionFill: string;
  /** In device pixels. */
  readonly fontSize: number;
  readonly fontFamily: string;
}

export type HorizontalPlace = "left" | "center" | "right";

/** A cell's own look over the theme's, prepared for the canvas. */
export interface Look {
  readonly font: string;
  /** In device pixels. */
  readonly fontSize: number;
  readonly color: string;
  readonly fill: string | null;
  /** `null` goes by the kind of the value. */
  readonly align: HorizontalPlace | null;
  readonly vertical: "top" | "middle" | "bottom";
  /** In CSS pixels. */
  readonly indent: number;
  readonly underlines: 0 | 1 | 2;
  readonly isStruck: boolean;
  readonly isWrapped: boolean;
  readonly border: PaintedBorder | null;
}

export interface PaintedLine {
  readonly color?: string;
  /** In CSS pixels. */
  readonly width: number;
  readonly style: "solid" | "dashed" | "dotted";
}

export interface PaintedBorder {
  readonly top?: PaintedLine;
  readonly right?: PaintedLine;
  readonly bottom?: PaintedLine;
  readonly left?: PaintedLine;
}

/** What `painted_as_json` of crates/document says, as far as the grid draws it. */
export interface PaintedStyle {
  readonly bold?: boolean;
  readonly italic?: boolean;
  readonly underline?: boolean | "double" | "singleAccounting" | "doubleAccounting";
  readonly strikethrough?: boolean;
  /** In CSS pixels. */
  readonly fontSize?: number;
  readonly fontFamily?: string;
  readonly color?: string;
  readonly backgroundColor?: string;
  readonly align?: string;
  readonly verticalAlign?: string;
  readonly indent?: number;
  readonly wrap?: boolean;
  readonly border?: PaintedBorder;
}

const LOOKS_MAX = 1_000;
/** Excel's indent is three times as wide as a blank. */
const INDENT_WIDTH = 9;

export function readTheme(element: HTMLElement, pixelRatio: number): Theme {
  const style = getComputedStyle(element);
  const read = (name: string, otherwise: string): string =>
    style.getPropertyValue(name).trim() || otherwise;
  return {
    background: read("--sheetwrite-bg", "#ffffff"),
    text: read("--sheetwrite-fg", "#1f2328"),
    line: read("--sheetwrite-grid-line", "#e1e4e8"),
    headerBackground: read("--sheetwrite-header-bg", "#f6f8fa"),
    headerText: read("--sheetwrite-header-fg", "#57606a"),
    selectionBorder: read("--sheetwrite-selection-border", "#0969da"),
    selectionFill: read("--sheetwrite-selection-bg", "rgba(9, 105, 218, 0.12)"),
    fontSize: Number.parseFloat(style.fontSize) * pixelRatio,
    fontFamily: style.fontFamily,
  };
}

/** Looks by their JSON, prepared for the canvas. */
export class Looks {
  readonly #prepared = new Map<string, Look>();
  readonly #pixelRatio: number;

  constructor(
    readonly theme: Theme,
    pixelRatio: number,
  ) {
    this.#pixelRatio = pixelRatio;
  }

  /** A number format may have a color for its section, such as red for negative numbers. */
  of(json: string, sectionColor = 0): Look {
    const key = sectionColor + json;
    const known = this.#prepared.get(key);
    if (known) return known;

    const plain = this.#prepare(JSON.parse(json));
    const look = { ...plain, color: SECTION_COLORS[sectionColor - 1] ?? plain.color };
    if (this.#prepared.size === LOOKS_MAX) this.#prepared.clear();
    this.#prepared.set(key, look);
    return look;
  }

  #prepare(style: PaintedStyle): Look {
    const { theme } = this;
    const fontSize = style.fontSize ? style.fontSize * this.#pixelRatio : theme.fontSize;
    const family = style.fontFamily
      ? `${JSON.stringify(style.fontFamily)}, ${theme.fontFamily}`
      : theme.fontFamily;
    return {
      font: `${style.italic ? "italic " : ""}${style.bold ? "bold " : ""}${fontSize}px ${family}`,
      fontSize,
      color: style.color ?? theme.text,
      fill: style.backgroundColor ?? null,
      align: isHorizontal(style.align) ? style.align : null,
      vertical: isVertical(style.verticalAlign) ? style.verticalAlign : "bottom",
      indent: (style.indent ?? 0) * INDENT_WIDTH,
      underlines: underlinesOf(style.underline),
      isStruck: style.strikethrough === true,
      isWrapped: style.wrap === true,
      border: style.border ?? null,
    };
  }
}

function underlinesOf(underline: PaintedStyle["underline"]): 0 | 1 | 2 {
  if (!underline) return 0;
  return underline === "double" || underline === "doubleAccounting" ? 2 : 1;
}

function isHorizontal(word: string | undefined): word is HorizontalPlace {
  return word === "left" || word === "center" || word === "right";
}

function isVertical(word: string | undefined): word is Look["vertical"] {
  return word === "top" || word === "middle" || word === "bottom";
}
