/**
 * The home page is one sheet: everything on it stands in the same columns and
 * rows. This module knows that sheet, and gives each scene of the page the
 * grid theme, the size and the frame loop that fit it. styles/home.css lays
 * out the page with the same numbers.
 */
import type { CellAddress, DocumentOp, Grid, SheetId, Style, Theme } from "@sheetwrite/core";

import { observeSiteTheme } from "../lib/site-theme.js";

export type PageKind = "wide" | "narrow" | "phone";

const COLUMN_COUNT = 40;
const PHONE_COLUMNS = 4;
const COLUMN_STEP_PX = 8;
const SMALL_COLUMN_STEP_PX = 4;
const COLUMN_PX = 96;
const ROW_PX = 32;
const TEXT_PX = 15;
const SMALL_TEXT_PX = 14;
const POINTS_PER_PIXEL = 0.75;
const LETTER_COUNT = 26;
/** Rows of the first grid, in front of the rows that the page itself counts on. */
export const FIRST_ROWS: Readonly<Record<PageKind, number>> = { wide: 25, narrow: 33, phone: 33 };

/** The page's texts stand in the middle of their rows; Excel's default is the bottom. */
export const MIDDLE = { alignment: { vertical: "center" } } satisfies Style;
/** A grid that is part of the page: its bars and tabs would be the page's second ones. */
export const QUIET = { tabs: false, toolbar: false, freezeBars: false } as const;

export const isStill = (): boolean => matchMedia("(prefers-reduced-motion: reduce)").matches;
export const clamp = (value: number, low: number, high: number): number =>
  Math.min(high, Math.max(low, value));
/** Fast at first, then slower: how things arrive. */
export const easeOut = (part: number): number => 1 - (1 - part) ** 3;
export const count = (value: number): string => value.toLocaleString("en-US");
/** A font's size in points, as cells have it, from the page's pixels. */
export const points = (pixels: number): number => pixels * POINTS_PER_PIXEL;
export const solid = (color: string): NonNullable<Style["fill"]> => ({ solid: color });

/** Asked of the window as home.css asks it: a scroll bar narrows the page, not the media queries. */
const is_from = (pixels: number): boolean => matchMedia(`(min-width: ${pixels}px)`).matches;
export const pageKind = (): PageKind =>
  is_from(1120) ? "wide" : is_from(700) ? "narrow" : "phone";
/** On the narrowest phones four columns need every pixel; `max-width: 359px` in the styles. */
const is_small_phone = (): boolean => !is_from(360);
/** How large titles in cells are, as a part of their usual size. */
export const titleScale = (): number => (is_small_phone() ? 0.88 : 1);
/** A large window shows the whole sheet larger. */
export const pageUnit = (): number => (is_from(2200) ? 1.5 : is_from(1700) ? 1.25 : 1);
/** Pixels of the draft at the page's present size. */
export const sized = (pixels: number): number => Math.round(pixels * pageUnit());

export interface PageColumns {
  readonly widths: readonly number[];
  readonly column: number;
  readonly gutter: number;
  /** How many columns show at their full width. */
  readonly whole: number;
}

/** The page's columns. They reach the window's edge and no further. */
export function pageColumns(width: number): PageColumns {
  const is_phone = pageKind() === "phone";
  // Row numbers of three digits need 40 pixels.
  const gutter = sized(is_phone ? 40 : 48);
  const step = is_small_phone() ? SMALL_COLUMN_STEP_PX : COLUMN_STEP_PX;
  const column = is_phone
    ? Math.floor((width - gutter) / (PHONE_COLUMNS * step)) * step
    : sized(COLUMN_PX);
  let rest = width - gutter;
  const widths = Array.from({ length: COLUMN_COUNT }, () => {
    const each = clamp(rest, 0, column);
    rest -= each;
    return each;
  });
  return {
    widths,
    column,
    gutter,
    whole: Math.min(COLUMN_COUNT, Math.floor((width - gutter) / column)),
  };
}

/** A time that a person can read: `0.4 ms`. */
export function inWords(ms: number): string {
  if (ms < 0.05) return "under 1 ms";
  return `${ms < 10 ? Number(ms.toFixed(1)) : Math.round(ms)} ms`;
}

export const cellAt = (sheet: SheetId, row: number, col: number): CellAddress => ({
  sheet,
  row,
  col,
});

/** Writes a value, or a formula when the text starts with `=`. */
export function entry(
  sheet: SheetId,
  row: number,
  col: number,
  content: string | number | null,
): DocumentOp {
  const is_formula = typeof content === "string" && content.startsWith("=");
  return {
    op: "set",
    addr: cellAt(sheet, row, col),
    value: is_formula ? { kind: "formula", src: content } : { kind: "literal", value: content },
  };
}

/** The letters of a column, counted from 0. */
export function columnLetters(col: number): string {
  const last = String.fromCharCode(65 + (col % LETTER_COUNT));
  return col < LETTER_COUNT ? last : columnLetters(Math.floor(col / LETTER_COUNT) - 1) + last;
}

/**
 * Reads the page's colors at `element` by their names in styles/home/colors.css.
 * A cell's style takes six digits, and the built stylesheet shortens `#ffffff`.
 */
export function colorsOf(element: Element): (name: string) => string {
  const style = getComputedStyle(element);
  return (name) => {
    const color = style.getPropertyValue(name).trim();
    return /^#[\da-f]{3}$/i.test(color) ? color.replaceAll(/[\da-f]/gi, "$&$&") : color;
  };
}

export interface PageThemeOptions {
  readonly gutter?: number;
  /** The other theme than the page's, for the person without a connection. */
  readonly night?: boolean;
}

/** The page's colors and sizes for a grid that stands in it. */
export function pageGridTheme({
  gutter = 48,
  night = false,
}: PageThemeOptions = {}): Partial<Theme> {
  const probe = document.createElement("div");
  const is_dark = document.documentElement.dataset.theme === "dark";
  probe.className = `sw-home-colors ${is_dark === night ? "sw-light" : "sw-inverse"}`;
  document.body.append(probe);
  const of = colorsOf(probe);
  const theme: Partial<Theme> = {
    font: `${sized(is_small_phone() ? SMALL_TEXT_PX : TEXT_PX)}px Archivo, system-ui, sans-serif`,
    bg: of("--paper"),
    fg: of("--ink"),
    gridLine: of("--line"),
    headerBg: of("--grid-head"),
    headerFg: of("--soft"),
    accent: of("--green"),
    selection: of("--grid-selection"),
    selectionBorder: of("--green"),
    rowHeight: sized(ROW_PX),
    headerHeight: sized(ROW_PX),
    rowHeaderWidth: sized(gutter),
  };
  probe.remove();
  return theme;
}

/** Calls back after the reader chose the other theme. */
export const onThemeChange = observeSiteTheme;

/** The cell that the page's formula bar shows and edits. */
export interface BarCell {
  readonly name: string;
  input(): string;
  /** A typed number arrives as a number. */
  write(content: string | number): void;
}

let show_in_bar: (cell: BarCell) => void = () => {};
/** The page's formula bar asks here for each cell that the reader chooses in a scene. */
export function connectBar(show: (cell: BarCell) => void): void {
  show_in_bar = show;
}
export const showInBar = (cell: BarCell): void => show_in_bar(cell);

/** Shows the cells that the reader chooses in `grid` in the page's formula bar. */
export function followInBar(grid: Grid, host: HTMLElement): void {
  grid.on("selection", ({ sheetFocus: focus }) => {
    if (!focus || !host.contains(document.activeElement)) return;
    const { sheet, row, col } = focus;
    const address = cellAt(sheet, row, col);
    showInBar({
      name: `${columnLetters(col)}${row + 1}`,
      input: () =>
        String(grid.store.getFormula(address) ?? grid.store.getCell(address).resolved ?? ""),
      write: (content) => {
        grid.applyTransaction({ patches: [entry(sheet, row, col, content)] });
      },
    });
  });
}

function required<Kind extends Element>(root: ParentNode, selector: string): Kind {
  const found = root.querySelector<Kind>(selector);
  if (found === null) throw new Error(`The home page has no ${selector}`);
  return found;
}
/** The element that the page's own markup (routes/index.tsx) always has. */
export { required as part };

/** The page's row at which an element of a scene starts, counted from 0. */
export function pageRowOf(element: Element): number {
  const rows = required(document, ".sw-home-rows").getBoundingClientRect();
  const top = element.getBoundingClientRect().top - rows.top;
  return FIRST_ROWS[pageKind()] + Math.round(top / sized(ROW_PX));
}

/** Shows `grid`'s host from its row `top` on, and keeps it there: the page scrolls, not the grid. */
export function standAt(host: HTMLElement, top: number): void {
  const scroller = required<HTMLElement>(host, ".sheetwrite-scroller");
  const stay = (): void => {
    if (scroller.scrollTop !== top * sized(ROW_PX)) scroller.scrollTop = top * sized(ROW_PX);
    if (scroller.scrollLeft !== 0) scroller.scrollLeft = 0;
  };
  scroller.style.overflow = "hidden";
  scroller.addEventListener("scroll", stay);
  stay();
}

/**
 * A sheet that can scroll inside the page: the wheel and the finger belong to
 * the page until the reader presses into the sheet, and again once the pointer
 * or the focus has left it.
 */
export function scrollsWhenEntered(host: HTMLElement): void {
  const enter = (is_inside: boolean): void => {
    host.toggleAttribute("data-inside", is_inside);
  };
  host.classList.add("sw-home-enters");
  host.addEventListener(
    "pointerdown",
    ({ pointerType: pointer }) => {
      if (pointer !== "touch") enter(true);
    },
    { capture: true },
  );
  // A finger that moves scrolls the page; one that taps enters the sheet.
  host.addEventListener("click", () => enter(true), { capture: true });
  host.addEventListener("pointerleave", ({ pointerType: pointer }) => {
    if (pointer !== "touch") enter(false);
  });
  addEventListener(
    "pointerdown",
    ({ target }) => {
      if (!(target instanceof Node && host.contains(target))) enter(false);
    },
    { capture: true },
  );
  host.addEventListener("keydown", ({ key }) => {
    if (key === "Escape") enter(false);
  });
  host.addEventListener(
    "wheel",
    (event) => {
      if (!host.hasAttribute("data-inside")) event.stopPropagation();
    },
    { capture: true, passive: true },
  );
}

/**
 * Runs `draw` in frames while the scene is on the screen and `draw` says that
 * there is more to come. The returned function asks for the next frame.
 */
export function frames(section: Element, draw: (time: number) => boolean): () => void {
  let waiting = 0;
  let is_seen = false;
  const ask = (): void => {
    waiting ||= requestAnimationFrame((time) => {
      waiting = 0;
      if (draw(time) && is_seen) ask();
    });
  };
  new IntersectionObserver((entries) => {
    is_seen = entries.at(-1)?.isIntersecting ?? false;
    if (is_seen) ask();
  }).observe(section);
  return ask;
}

export interface SharpCanvas {
  readonly context: CanvasRenderingContext2D;
  readonly width: number;
  readonly height: number;
}

/** An empty canvas as sharp as the screen, with its size in CSS pixels. */
export function sharp(canvas: HTMLCanvasElement): SharpCanvas {
  const scale = devicePixelRatio;
  const { clientWidth: width, clientHeight: height } = canvas;
  const context = canvas.getContext("2d");
  if (context === null) throw new Error("This browser has no canvas");
  if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
  }
  context.setTransform(scale, 0, 0, scale, 0, 0);
  context.clearRect(0, 0, width, height);
  return { context, width, height };
}

/** Starts one part of the page: its section holds the markup that routes/index.tsx rendered. */
export type StartScene = (section: HTMLElement) => Promise<void>;
