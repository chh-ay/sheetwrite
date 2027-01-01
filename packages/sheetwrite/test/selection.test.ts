import { expect, it } from "bun:test";

import { areasName } from "#grid/address";
import { type Area, areaBetween, contains, withoutOverlaps } from "#grid/selection";

const area = (row: number, column: number, lastRow: number, lastColumn: number): Area =>
  areaBetween({ row, column }, { row: lastRow, column: lastColumn }, null);

const columns = (first: number, last: number): Area =>
  areaBetween({ row: 0, column: first }, { row: 0, column: last }, "columns");

it("names each selected cell once, and the active one first", () => {
  const areas = [area(1, 1, 4, 4), area(3, 3, 6, 6), area(2, 2, 3, 3), area(1, 1, 4, 4)];
  const active = { row: 3, column: 3 };
  const parts = withoutOverlaps(areas, active);

  expect(parts[0]).toEqual(area(3, 3, 3, 3));
  for (let row = 0; row < 9; row++) {
    for (let column = 0; column < 9; column++) {
      const count = parts.filter((part) => contains(part, { row, column })).length;
      const isSelected = areas.some((selected) => contains(selected, { row, column }));
      expect(count).toBe(isSelected ? 1 : 0);
    }
  }
});

it("keeps whole lines whole, and takes cells out that lie in them", () => {
  const areas = [area(0, 2, 5, 5), columns(2, 3), columns(3, 4), columns(2, 4)];
  expect(areasName(withoutOverlaps(areas))).toBe("C:D,E:E,F1:F6");
});
