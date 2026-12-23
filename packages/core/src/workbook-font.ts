// The canvas font of cells without their own family or size, from the
// workbook default font (Excel's Normal style font) and the host theme.

import { cssFontFamily } from "./css-font-family.js";
import type { WorkbookFont } from "./types/document.js";
import type { Theme } from "./types/render.js";

const CJK_SANS = ["PingFang SC", "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC"];
const CJK_SERIF = ["Songti SC", "STSong", "Noto Serif CJK SC", "Source Han Serif SC"];

/**
 * Families to try, in order, after a workbook default font the browser
 * lacks, by lower-case family name. Each list starts with the family's other
 * name, then fonts with close metrics, so text widths and wrapping stay near
 * Excel's: Carlito is metric-compatible with Calibri, and Liberation Sans and
 * Arimo with Arial. Aptos Narrow digits are as wide as Calibri's. A `Map`,
 * because document family names such as `constructor` must not reach
 * `Object.prototype`.
 */
const FALLBACK_FAMILIES: ReadonlyMap<string, readonly string[]> = new Map([
  ["aptos narrow", ["Aptos", "Calibri", "Carlito"]],
  ["aptos", ["Calibri", "Carlito"]],
  ["calibri", ["Carlito"]],
  ["arial", ["Liberation Sans", "Arimo", "Helvetica"]],
  ["dengxian", ["等线", ...CJK_SANS]],
  ["等线", ["DengXian", ...CJK_SANS]],
  ["simsun", ["宋体", ...CJK_SERIF]],
  ["宋体", ["SimSun", ...CJK_SERIF]],
]);

const FONT_SIZE_PX = /(\d+(?:\.\d+)?)px/;
/** Canvas font sizes keep two decimals: 11pt is 14.67px. */
const SIZE_PRECISION = 100;

/**
 * The canvas font of cells without their own family or size: the workbook
 * default font and its fallbacks, then the families of `theme_font`. Weight
 * and style tokens of `theme_font` tune the host's own font, so the workbook
 * font leaves them out.
 */
function workbook_cell_font(theme_font: string, font: WorkbookFont): string {
  const size = FONT_SIZE_PX.exec(theme_font);
  const theme_families = size === null ? "" : theme_font.slice(size.index + size[0].length).trim();
  const families = [
    font.fontFamily,
    ...(FALLBACK_FAMILIES.get(font.fontFamily.toLowerCase()) ?? []),
  ]
    .map(cssFontFamily)
    .join(", ");
  const px = Math.round(font.fontSize * SIZE_PRECISION) / SIZE_PRECISION;
  return theme_families ? `${px}px ${families}, ${theme_families}` : `${px}px ${families}`;
}

/** `theme` with the workbook default font as its font; `theme` itself when the workbook has none. */
export function withWorkbookFont(theme: Theme, font: WorkbookFont | undefined): Theme {
  return font === undefined ? theme : { ...theme, font: workbook_cell_font(theme.font, font) };
}
