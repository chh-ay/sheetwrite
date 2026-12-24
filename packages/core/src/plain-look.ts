import type { PaintedStyle } from "./types/painted-style.js";

/** What a cell shows that nothing gives a format, in a workbook without a plain style of its own. */
export const PLAIN_LOOK: PaintedStyle = Object.freeze({ verticalAlign: "bottom" });
