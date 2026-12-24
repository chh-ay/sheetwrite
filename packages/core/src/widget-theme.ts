import { contrastRatio, parseRgbColor, relativeLuminance } from "./color-contrast.js";
import type { Theme } from "./types/render.js";

/**
 * Text on the accent (a primary button, a checked box's mark): the theme's
 * `bg` or `fg`, whichever contrasts more with `accent`, so a light accent in
 * a dark theme gets dark text and a dark one light text. A colour the parser
 * cannot read keeps `bg`.
 */
function on_accent(theme: Theme): string {
  const accent = parseRgbColor(theme.accent);
  const bg = parseRgbColor(theme.bg);
  const fg = parseRgbColor(theme.fg);
  if (!accent || !bg || !fg) return theme.bg;

  const accent_luminance = relativeLuminance(accent);
  const on_bg = contrastRatio(relativeLuminance(bg), accent_luminance);
  const on_fg = contrastRatio(relativeLuminance(fg), accent_luminance);
  return on_fg > on_bg ? theme.fg : theme.bg;
}

/** The theme's colours and the custom properties that set them, and that the parts over the cells read. */
export const THEME_COLOR_VARS = {
  bg: "--sheetwrite-bg",
  fg: "--sheetwrite-fg",
  gridLine: "--sheetwrite-grid-line",
  automaticBorder: "--sheetwrite-automatic-border",
  headerBg: "--sheetwrite-header-bg",
  headerFg: "--sheetwrite-header-fg",
  accent: "--sheetwrite-accent",
  selection: "--sheetwrite-selection",
  selectionBorder: "--sheetwrite-selection-border",
  fillHandle: "--sheetwrite-fill-handle",
  searchMatch: "--sheetwrite-search-match",
  searchActiveMatch: "--sheetwrite-search-active",
  highlight: "--sheetwrite-highlight",
} as const satisfies Partial<Record<keyof Theme, string>>;

/**
 * Gives the parts over the cells (editor, freeze bars, objects) the colours
 * the canvas paints with. They go on the grid's viewport and not on its host:
 * `replaceTheme` reads the app's own values from the host.
 */
export function seedViewportTheme(viewport: HTMLElement, theme: Theme): void {
  for (const [key, name] of Object.entries(THEME_COLOR_VARS)) {
    viewport.style.setProperty(name, String(theme[key as keyof typeof THEME_COLOR_VARS]));
  }
}

/**
 * Custom properties the built-in widgets (find bar, toolbar, context menu) read
 * for their cosmetic styling. The stylesheet parts read them with `var(...)`.
 * They are seeded here from the resolved {@link Theme}, so the default look
 * follows the theme, and host CSS can still restyle every widget.
 */
const WIDGET_THEME_VARS = {
  "--sheetwrite-widget-font": (t: Theme) => t.font,
  "--sheetwrite-widget-bg": (t: Theme) => t.bg,
  "--sheetwrite-widget-fg": (t: Theme) => t.fg,
  "--sheetwrite-widget-border": (t: Theme) => t.gridLine,
  "--sheetwrite-widget-accent": (t: Theme) => t.accent,
  "--sheetwrite-widget-on-accent": on_accent,
  "--sheetwrite-widget-selection": (t: Theme) => t.selection,
  "--sheetwrite-toolbar-bg": (t: Theme) => t.headerBg,
  "--sheetwrite-toolbar-fg": (t: Theme) => t.headerFg,
  "--sheetwrite-menu-hover": (t: Theme) => t.gridLine,
} as const;

/**
 * Seeds the widget custom properties from `theme` onto the grid *root* — the
 * shared host element that parents every built-in widget.
 *
 * They are declared on the ancestor (not each widget element) on purpose: an
 * inline custom property set on the widget element itself would outrank any
 * author rule, but an *inherited* value is overridden by a rule matching the
 * widget directly. That is what lets a host `.sheetwrite-find { --sheetwrite-
 * widget-bg: … }` (or a bare cosmetic override like `background: …`, which the
 * stylesheet sets, not an inline style) win without `!important`.
 *
 * Idempotent: every widget seeds the same theme-derived values, so calling it
 * from each constructor on the shared root simply reasserts them.
 */
export function seedWidgetTheme(root: HTMLElement, theme: Theme): void {
  for (const [name, pick] of Object.entries(WIDGET_THEME_VARS)) {
    root.style.setProperty(name, String(pick(theme)));
  }
}
