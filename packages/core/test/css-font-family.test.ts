import { expect, test } from "bun:test";

import { fontFor } from "../src/canvas-paint.js";
import { cssFontFamily, firstFontFamily } from "../src/css-font-family.js";
import { DEFAULT_THEME } from "../src/grid.js";

const NAMES = [
  "Times New Roman",
  "等线",
  'The "Real" One',
  "It's",
  "Arial, serif",
  'Arial"; color: red; x: "',
  "a/b",
  "back\\slash",
  "ends with\\",
  "\\41 is no letter",
];

test("a font name is one family, whatever it holds", () => {
  for (const name of NAMES) {
    const css = cssFontFamily(name);
    expect(css.replace(/\\./gsu, "")).toMatch(/^"[^"]*"$/u);
    expect(firstFontFamily(`${css}, sans-serif`)).toBe(name);
  }
});

test("a family list from another app gives its first name", () => {
  expect(firstFontFamily(" Calibri , sans-serif")).toBe("Calibri");
  expect(firstFontFamily("'Segoe UI', Arial")).toBe("Segoe UI");
  expect(firstFontFamily('"\\7b49 线"')).toBe("等线");
  expect(firstFontFamily("")).toBe("");
});

test("the painter keeps the size and the theme's fonts beside any name", () => {
  const theme = { ...DEFAULT_THEME, font: "13px system-ui, sans-serif" };
  for (const name of NAMES) {
    const font = fontFor(theme, { fontFamily: name, fontSize: 20 });
    expect(font).toBe(`20px ${cssFontFamily(name)}, system-ui, sans-serif`);
  }
});
