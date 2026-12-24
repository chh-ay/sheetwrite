import { beforeAll, expect, spyOn, test } from "bun:test";

import { getEngine } from "../src/engine.js";
import { initSheetwrite } from "../src/grid.js";
import { StyleList } from "../src/store/style-list.js";
import { WindowStyles } from "../src/store/window-styles.js";
import type { Column } from "../src/types/cell.js";

beforeAll(() => initSheetwrite());

function open_list() {
  const store = new (getEngine().CellStore)();
  return { store, list: new StyleList(() => store) };
}

const PLAIN: Column = { key: "a", header: "A", width: 75 };
const MONEY: Column = {
  key: "b",
  header: "B",
  width: 75,
  numberFormat: "0.00",
  cellStyle: { font: { bold: true, color: "#ff0000" } },
};

test("a cell shows its own format or its column's, never a mix", () => {
  const { list } = open_list();
  const italic = list.numberOf({ font: { italic: true } });

  // Two rows: both cells without a format, then both in italics.
  const window = new WindowStyles(list, Uint32Array.of(0, 0, 1, 1), Uint32Array.of(0, italic), [
    PLAIN,
    MONEY,
  ]);
  const looks = window.painted();
  const [plain, money, first, second] = Array.from(window.places, (place) => looks[place]);
  expect(plain).toEqual({ verticalAlign: "bottom" });
  expect(money).toEqual({
    bold: true,
    color: "#ff0000",
    numberFormat: "0.00",
    verticalAlign: "bottom",
  });
  expect(first).toEqual({ italic: true, verticalAlign: "bottom" });
  expect(second).toEqual(first);
});

test("a change goes over what the cell shows, can turn it off, and is made once", () => {
  const { store, list } = open_list();
  const cells = 1_000;
  const window = new WindowStyles(list, new Uint32Array(cells), Uint32Array.of(0), [MONEY]);

  const asked = spyOn(store, "changedStyles");
  for (let cell = 1; cell < cells; cell++) window.change(cell, "rule", { font: { bold: false } });
  expect(asked).toHaveBeenCalledTimes(1);

  const looks = window.painted();
  expect(looks[window.places[0]!]?.bold).toBe(true);
  expect(looks[window.places[cells - 1]!]).toEqual({
    color: "#ff0000",
    numberFormat: "0.00",
    verticalAlign: "bottom",
  });
});
