/** What the canvas takes from the page's CSS. */
export interface Theme {
  readonly background: string;
  readonly text: string;
  readonly line: string;
  readonly headerBackground: string;
  readonly headerText: string;
  readonly selectionBorder: string;
  /** In device pixels. */
  readonly fontSize: number;
  readonly fontFamily: string;
}

/** A cell's own look over the theme's. */
export interface Look {
  readonly font: string;
  readonly color: string;
  readonly fill: string | null;
  readonly align: "left" | "center" | "right" | null;
}

/** What `paintedStylesAsJson` says, as far as the grid draws it. */
interface PaintedStyle {
  readonly bold?: boolean;
  readonly italic?: boolean;
  readonly color?: string;
  readonly backgroundColor?: string;
  readonly align?: "left" | "center" | "right";
}

const LOOKS_MAX = 1_000;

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
    fontSize: Number.parseFloat(style.fontSize) * pixelRatio,
    fontFamily: style.fontFamily,
  };
}

/** Looks by their JSON, prepared for the canvas. */
export class Looks {
  readonly #prepared = new Map<string, Look>();

  constructor(readonly theme: Theme) {}

  of(json: string): Look {
    const known = this.#prepared.get(json);
    if (known) return known;

    const style: PaintedStyle = JSON.parse(json);
    const { fontSize, fontFamily, text } = this.theme;
    const look: Look = {
      font: `${style.italic ? "italic " : ""}${style.bold ? "bold " : ""}${fontSize}px ${fontFamily}`,
      color: style.color ?? text,
      fill: style.backgroundColor ?? null,
      align: style.align ?? null,
    };
    if (this.#prepared.size === LOOKS_MAX) this.#prepared.clear();
    this.#prepared.set(json, look);
    return look;
  }
}
