import { beforeAll, expect, spyOn, test } from "bun:test";

import { getEngine } from "../src/engine.js";
import { initSheetwrite } from "../src/grid.js";
import { NOT_LISTED, StyleList } from "../src/store/style-list.js";
import type { Style } from "../src/types/style.js";

beforeAll(() => initSheetwrite());

function open_list() {
  const store = new (getEngine().CellStore)();
  return { store, list: new StyleList(() => store) };
}

const TURNED_ON_AND_OFF: [on: Style, off: Style][] = [
  [{ font: { bold: true } }, { font: { bold: false } }],
  [{ font: { italic: true } }, { font: { italic: false } }],
  [{ font: { underline: "single" } }, { font: { underline: "none" } }],
  [{ font: { strikethrough: true } }, { font: { strikethrough: false } }],
  [{ alignment: { wrapText: true } }, { alignment: { wrapText: false } }],
];

test("a cell can turn off what its column turns on, and keeps the rest", () => {
  const { list } = open_list();
  const red: Style = { font: { color: "#ff0000" } };

  for (const [on, off] of TURNED_ON_AND_OFF) {
    const column = list.changed(Uint32Array.of(list.numberOf(red)), on);
    const cell = list.changed(column, off);
    expect(cell[0]).not.toBe(NOT_LISTED);
    expect(list.get(cell[0]!)).toEqual(red);

    // Without another property the cell is plain, and still has a format of its own.
    const plain = list.changed(Uint32Array.of(list.numberOf(on)), off);
    expect(plain[0]).not.toBe(NOT_LISTED);
    expect(list.get(plain[0]!)).toEqual({});
  }
});

test("known styles are painted without asking the engine again", () => {
  const { store, list } = open_list();
  const asked = spyOn(store, "paintedStylesAsJson");
  const bold = list.numberOf({ font: { bold: true } });
  const accent = list.numberOf({ fill: { solid: { theme: "accent1" } } });

  const window = Uint32Array.of(bold, NOT_LISTED, accent, bold);
  const [first, plain, filled, again] = list.painted(window);
  expect(first).toEqual({ bold: true, verticalAlign: "bottom" });
  expect(plain).toEqual({ verticalAlign: "bottom" });
  expect(filled?.backgroundColor).toBe("#4472c4");
  expect(again).toBe(first);

  list.painted(window);
  expect(asked).toHaveBeenCalledTimes(1);

  const black = "#000000";
  list.setTheme({
    dark1: black,
    light1: black,
    dark2: black,
    light2: black,
    accent1: "#123456",
    accent2: black,
    accent3: black,
    accent4: black,
    accent5: black,
    accent6: black,
    hyperlink: black,
    followedHyperlink: black,
  });
  expect(list.painted(Uint32Array.of(accent))[0]?.backgroundColor).toBe("#123456");
});

test("the same change is made once in the engine, for each format before it", () => {
  const { store, list } = open_list();
  const asked = spyOn(store, "changedStyles");
  const red = list.numberOf({ font: { color: "#ff0000" } });
  const bold: Style = { font: { bold: true } };

  const [bold_red] = list.changed(Uint32Array.of(red), bold);
  const both = list.changed(Uint32Array.of(NOT_LISTED, red, NOT_LISTED), bold);

  expect(both[1]).toBe(bold_red);
  expect(list.get(both[0]!)).toEqual(bold);
  expect(both[2]).toBe(both[0]);
  list.changed(both, { font: { bold: true } });
  expect(asked).toHaveBeenCalledTimes(3);

  // The engine shows a plain cell in another way now, so nothing remembered counts.
  list.setPlain({ font: { italic: true } });
  const [after] = list.changed(Uint32Array.of(NOT_LISTED), bold);
  expect(list.get(after!)).toEqual({ font: { bold: true, italic: true } });
});
