import type { ChartColors } from "./types/chart.js";
import type { WorkbookThemeColors } from "./types/document.js";

/** One automatic series color of a `ChartColors` palette. */
export interface ChartPaletteColor {
  /** The theme color: `accent1` to `accent6`, or `tx1`, the text color. */
  readonly theme: string;
  /** The share of black (below 0) or white (above 0) mixed into it; 0 is the color itself. */
  readonly mix: number;
}

/** The accents of the colorful palettes, after the ChartColorPalette list of DevExpress's Office File API. */
const COLORFUL: Readonly<Record<string, readonly number[]>> = {
  colorful2: [1, 3, 5],
  colorful3: [2, 4, 6],
  colorful4: [6, 5, 4],
};
/** Six steps from dark to light that the monochromatic palettes repeat. */
const SHADES = [-0.5, -0.25, 0, 0.25, 0.5, 0.7];
/** Six tints of the text color that Monochromatic Palette 7 repeats. */
const TINTS = [0, 0.25, 0.45, 0.6, 0.75, 0.85];
/**
 * The automatic colors after the sixth series: the six accents again, with
 * the `cs:variation` steps of Excel's Colorful Palette 1. Each is the share
 * of black (below 0) or white (above 0) mixed in, for `lumMod` (and `lumOff`):
 * 60%, 80% + 20%, 80%, 60% + 40%, 50%, 70% + 30%, 70%, 50% + 50%.
 */
const VARIATIONS = [0, -0.4, 0.2, -0.2, 0.4, -0.5, 0.3, -0.3, 0.5];
const ACCENT_COUNT = 6;

/** The automatic color of series (or pie slice) `index` of `palette`. */
export function chartPaletteColor(palette: ChartColors, index: number): ChartPaletteColor {
  const accents = COLORFUL[palette];
  if (accents) return { theme: `accent${accents[index % accents.length]}`, mix: 0 };

  // Monochromatic Palette 1 to 6 run dark to light, 8 to 13 light to dark.
  const number = Number(palette.slice("monochromatic".length));
  const step = index % SHADES.length;
  if (number === 7) return { theme: "tx1", mix: TINTS[step] ?? 0 };
  const reversed = number > 7;
  return {
    theme: `accent${reversed ? number - 7 : number}`,
    mix: SHADES[reversed ? SHADES.length - 1 - step : step] ?? 0,
  };
}

/**
 * The CSS color of a model color: a theme accent reads the grid element's
 * `--sheetwrite-chart-N`, and without one `--sheetwrite-chart-default-N`,
 * the accent of Excel's default Office theme or, inside a chart that
 * `setChartThemeColors` gave a workbook theme, the workbook's.
 */
export function chartCssColor(color: string): string {
  if (!color.startsWith("accent")) return color;
  const number = color.slice("accent".length);
  return `var(--sheetwrite-chart-${number}, var(--sheetwrite-chart-default-${number}))`;
}

/**
 * Give the charts `element` draws the accents of the workbook theme, as the
 * `--sheetwrite-chart-default-N` properties that `chartCssColor` reads; a
 * workbook without a theme keeps Excel's default Office theme.
 */
export function setChartThemeColors(
  element: ElementCSSInlineStyle,
  colors: WorkbookThemeColors | undefined,
): void {
  if (!colors) return;
  const accents = [
    colors.accent1,
    colors.accent2,
    colors.accent3,
    colors.accent4,
    colors.accent5,
    colors.accent6,
  ];
  for (const [index, accent] of accents.entries()) {
    element.style.setProperty(`--sheetwrite-chart-default-${index + 1}`, accent);
  }
}

/**
 * The CSS color of series (or pie slice) `index` of `palette`. Without one,
 * Excel's Colorful Palette 1: the six theme accents in turn, then darker and
 * lighter variations of them. Accents read `chartCssColor` and the text
 * color `--sheetwrite-fg`, so palettes follow the theme; shades and tints
 * mix in black or white. Outside a grid, as in the shell's Change Colors
 * gallery, the text color is the widgets' ink.
 */
export function chartPaletteCss(palette: ChartColors | undefined, index: number): string {
  const { theme, mix } =
    palette === undefined
      ? {
          theme: `accent${(index % ACCENT_COUNT) + 1}`,
          mix: VARIATIONS[Math.floor(index / ACCENT_COUNT) % VARIATIONS.length] ?? 0,
        }
      : chartPaletteColor(palette, index);
  const base =
    theme === "tx1" ? "var(--sheetwrite-fg, var(--sheetwrite-color-text))" : chartCssColor(theme);
  if (mix === 0) return base;
  const share = Math.round((1 - Math.abs(mix)) * 100);
  return `color-mix(in srgb, ${base} ${share}%, ${mix < 0 ? "black" : "white"})`;
}

/**
 * How Office's Chart Colors part steps through the palette's colors
 * (`ST_ColorStyleMethod` of MS-ODRAWXML), and the colors it lists.
 */
export function chartPaletteStyle(palette: ChartColors): { method: string; colors: string[] } {
  const accents = COLORFUL[palette];
  if (accents) return { method: "cycle", colors: accents.map((accent) => `accent${accent}`) };
  const number = Number(palette.slice("monochromatic".length));
  return {
    method: number > 7 ? "withinLinearReversed" : "withinLinear",
    colors: [chartPaletteColor(palette, 0).theme],
  };
}
