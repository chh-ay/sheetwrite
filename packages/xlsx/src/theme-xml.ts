import type { WorkbookThemeColors } from "@sheetwrite/core";

import { DRAWINGML_NS, RELATIONSHIPS_NS } from "./format.js";

export const THEME_PART = "xl/theme/theme1.xml";
export const THEME_CONTENT = "application/vnd.openxmlformats-officedocument.theme+xml";
export const THEME_REL = `${RELATIONSHIPS_NS}/theme`;

/** The colors that a workbook without a theme of its own shows theme colors in. */
export const OFFICE_THEME_COLORS: WorkbookThemeColors = {
  dark1: "#000000",
  light1: "#ffffff",
  dark2: "#44546a",
  light2: "#e7e6e6",
  accent1: "#4472c4",
  accent2: "#ed7d31",
  accent3: "#a5a5a5",
  accent4: "#ffc000",
  accent5: "#5b9bd5",
  accent6: "#70ad47",
  hyperlink: "#0563c1",
  followedHyperlink: "#954f72",
};

/** Excel's default theme fonts, which a theme part must name. */
const MAJOR_FONT = "Aptos Display";
const MINOR_FONT = "Aptos Narrow";

/** The theme slots of CT_ColorScheme, in its order, with the model color each holds. */
const COLOR_SLOTS = [
  ["dk1", "dark1"],
  ["lt1", "light1"],
  ["dk2", "dark2"],
  ["lt2", "light2"],
  ["accent1", "accent1"],
  ["accent2", "accent2"],
  ["accent3", "accent3"],
  ["accent4", "accent4"],
  ["accent5", "accent5"],
  ["accent6", "accent6"],
  ["hlink", "hyperlink"],
  ["folHlink", "followedHyperlink"],
] as const;

/**
 * A theme part holding `colors`, for a workbook whose theme colors came from
 * no kept theme part. CT_FormatScheme requires three styles in each list;
 * plain fills and lines stand in for Office's, which no Sheetwrite drawing
 * refers to.
 */
export function themeXml(colors: WorkbookThemeColors): string {
  const scheme = COLOR_SLOTS.map(
    ([slot, key]) =>
      `<a:${slot}><a:srgbClr val="${colors[key].slice(1).toUpperCase()}"/></a:${slot}>`,
  ).join("");
  const font = (name: string) =>
    `<a:latin typeface="${name}"/><a:ea typeface=""/><a:cs typeface=""/>`;
  const fill = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>';
  const three = (style: string) => style.repeat(3);
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="${DRAWINGML_NS}" name="Office Theme"><a:themeElements><a:clrScheme name="Office">${scheme}</a:clrScheme><a:fontScheme name="Office"><a:majorFont>${font(MAJOR_FONT)}</a:majorFont><a:minorFont>${font(MINOR_FONT)}</a:minorFont></a:fontScheme><a:fmtScheme name="Office"><a:fillStyleLst>${three(fill)}</a:fillStyleLst><a:lnStyleLst>${three(`<a:ln w="6350">${fill}</a:ln>`)}</a:lnStyleLst><a:effectStyleLst>${three("<a:effectStyle><a:effectLst/></a:effectStyle>")}</a:effectStyleLst><a:bgFillStyleLst>${three(fill)}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`;
}
