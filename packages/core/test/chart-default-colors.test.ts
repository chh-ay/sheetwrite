import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

const TOKENS = readFileSync(new URL("../styles/tokens.css", import.meta.url), "utf8");
const SERIES = 6;
/**
 * Least CIE76 distance between two of the first six series. The light
 * theme's closest pair (accents 1 and 4) is 26.6 apart; a dark pair as close
 * as 10 reads as one colour on a line chart.
 */
const MIN_SERIES_DISTANCE = 25;
/** WCAG 1.4.11: a graphic against its surface. */
const MIN_CONTRAST = 3;

/** The `--sheetwrite-chart-default-N` colours and the surface of the rule that starts with `selector`. */
function theme(selector: string, background: string): { series: string[]; background: string } {
  const start = TOKENS.indexOf(`${selector}\n`);
  const rule = TOKENS.slice(TOKENS.indexOf("{", start) + 1, TOKENS.indexOf("}", start));
  const series = Array.from({ length: SERIES }, (_, index) => {
    const match = new RegExp(`--sheetwrite-chart-default-${index + 1}:\\s*(#[0-9a-f]{6})`).exec(
      rule,
    );
    if (!match?.[1]) throw new Error(`series ${index + 1} has no colour under ${selector}`);
    return match[1];
  });
  return { series, background };
}

function channels(hex: string): number[] {
  return [1, 3, 5].map((offset) => Number.parseInt(hex.slice(offset, offset + 2), 16) / 255);
}

function linear(channel: number): number {
  return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
}

function luminance(hex: string): number {
  const [red = 0, green = 0, blue = 0] = channels(hex).map(linear);
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function contrast(left: string, right: string): number {
  const [light, dark] = [luminance(left), luminance(right)].sort((a, b) => b - a);
  return ((light ?? 0) + 0.05) / ((dark ?? 0) + 0.05);
}

/** CIELAB of an sRGB colour, D65. */
function lab(hex: string): number[] {
  const [red = 0, green = 0, blue = 0] = channels(hex).map(linear);
  const xyz = [
    (0.4124 * red + 0.3576 * green + 0.1805 * blue) / 0.95047,
    0.2126 * red + 0.7152 * green + 0.0722 * blue,
    (0.0193 * red + 0.1192 * green + 0.9505 * blue) / 1.08883,
  ].map((value) => (value > 0.008856 ? Math.cbrt(value) : 7.787 * value + 16 / 116));
  const [x = 0, y = 0, z = 0] = xyz;
  return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
}

function distance(left: string, right: string): number {
  const [l1 = 0, a1 = 0, b1 = 0] = lab(left);
  const [l2 = 0, a2 = 0, b2 = 0] = lab(right);
  return Math.hypot(l1 - l2, a1 - a2, b1 - b2);
}

describe("default chart series colours", () => {
  /**
   * Goal: in either theme, a chart's first six series can be told apart and
   * stand out from the chart's surface. Method: read each theme's colours
   * from tokens.css, then check every pair's CIELAB distance and each
   * colour's contrast with the theme's background.
   */
  it.each([
    ["light", theme(".sheetwrite,\n.sheetwrite-shell {", "#ffffff")],
    ["dark", theme(".dark .sheetwrite-shell {", "#0b0b0c")],
  ])("keeps the first six series apart in the %s theme", (_name, { series, background }) => {
    const faint = series.filter((color) => contrast(color, background) < MIN_CONTRAST);
    const close = series.flatMap((color, index) =>
      series
        .slice(index + 1)
        .filter((other) => distance(color, other) < MIN_SERIES_DISTANCE)
        .map((other) => `${color} ${other}`),
    );
    expect({ faint, close }).toEqual({ faint: [], close: [] });
  });
});
