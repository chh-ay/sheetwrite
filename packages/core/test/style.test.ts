import { beforeAll, expect, test } from "bun:test";

import { getEngine } from "../src/engine.js";
import { initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import type { Column } from "../src/types/cell.js";
import type { Workbook } from "../src/types/document.js";
import type { Alignment, Borders, CellProtection, FontStyle, Style } from "../src/types/style.js";

beforeAll(() => initSheetwrite());

/** A property that the type gains has to come here, or this doesn't compile. */
type Every<T> = { [K in keyof T]-?: NonNullable<T[K]> };

const FONT: Every<FontStyle> = {
  name: 'The "Real" One, serif',
  size: 10.5,
  color: { theme: "accent1", tint: -0.5 },
  bold: true,
  italic: true,
  underline: "doubleAccounting",
  strikethrough: true,
  position: "superscript",
  outline: true,
  shadow: true,
  condense: true,
  extend: true,
  themeFont: "body",
  family: "swiss",
  characterSet: 161,
};

const BORDERS: Every<Omit<Borders, "innerVertical" | "innerHorizontal">> = {
  left: { style: "slantDashDot", color: "#123456" },
  right: { style: "hair" },
  top: { style: "double", color: { indexed: 10 } },
  bottom: { style: "mediumDashDotDot", color: { rgb: "#4472c4", tint: 0.5 } },
  diagonal: { line: { style: "thin" }, up: true, down: true },
};

const ALIGNMENT: Every<Alignment> = {
  horizontal: "centerAcrossSelection",
  vertical: "distributed",
  rotation: { degrees: -45 },
  wrapText: true,
  shrinkToFit: true,
  indent: 3,
  relativeIndent: -2,
  justifyLastLine: true,
  readingOrder: "rightToLeft",
};

const PROTECTION: Every<CellProtection> = { locked: false, formulaHidden: true };

const WHOLE: Every<Style> = {
  numberFormat: { code: '0.00 "kg"' },
  font: FONT,
  fill: {
    gradient: {
      shape: { from: { left: 0.25, right: 0.75, top: 0, bottom: 1 } },
      stops: [
        { position: 0, color: "#ffffff" },
        { position: 1, color: { theme: "text2" } },
      ],
    },
  },
  borders: BORDERS,
  alignment: ALIGNMENT,
  protection: PROTECTION,
};

/** Tints are stored in steps of 1/32,767, so the numbers come back a little different. */
function rounded(style: Style): unknown {
  return JSON.parse(JSON.stringify(style), (_, value) =>
    typeof value === "number" ? Math.round(value * 1_000) / 1_000 : value,
  );
}

test("the engine keeps every property of a style", () => {
  const store = new (getEngine().CellStore)();
  const styles: Style[] = [
    WHOLE,
    { numberFormat: { builtIn: 10 }, fill: { solid: "#ffff00" } },
    { fill: { pattern: { style: "darkUp", lineColor: "#ff0000", backgroundColor: "#00ff00" } } },
    { fill: { gradient: { shape: { angle: 400 }, stops: [{ position: 0, color: "#ffffff" }] } } },
    { alignment: { rotation: { stacked: true } } },
    { alignment: { rotation: { byContext: true } } },
  ];

  const numbers = styles.map((style) => store.styleNumber(JSON.stringify(style)));
  const kept: Style[] = JSON.parse(store.stylesAsJson(numbers));
  expect(kept.map(rounded)).toEqual(styles.map(rounded));
  store.free();
});

test("a style in the shape of 0.8 is refused with the new place of its property", () => {
  const store = new (getEngine().CellStore)();
  expect(() => store.styleNumber('{"bold":true}')).toThrow(/font\.bold/u);
  expect(() => store.styleNumber('{"verticalAlign":"middle"}')).toThrow(/alignment\.vertical/u);
  store.free();
});

test.each([
  [
    { cellStyle: { bold: true, numberFormat: "0%" } },
    "A column's number format is its numberFormat",
  ],
  [{ type: "number" }, "A column has no type"],
])("an app that still gives a column %j is told what to use", (old_fields, message) => {
  const column: Column = { key: "rate", header: "Rate", width: 80, numberFormat: "0.00" };
  const workbook = (fields: object): Workbook => ({
    activeSheet: "s1",
    sheets: [{ id: "s1", name: "Sheet", rowCount: 1, columns: [{ ...column, ...fields }] }],
  });
  expect(() => new SheetwriteStore(workbook(old_fields))).toThrow(message);

  using store = new SheetwriteStore(workbook({}));
  const patch = old_fields as unknown as Partial<Column>;
  const result = store.applyTransaction({
    patches: [{ op: "setColumn", sheet: "s1", col: 0, patch }],
  });

  expect(result.status).toBe("rejected");
  expect(store.getWorkbook().sheets[0]!.columns[0]).toEqual(column);
});
