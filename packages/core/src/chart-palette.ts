import type { ChartColors } from "./types/chart.js";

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
