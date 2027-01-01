import { expect, it } from "bun:test";

import { Viewport } from "#grid/viewport";

it("stays at the first cell of a sheet that is smaller than the grid", () => {
  const viewport = new Viewport(800, 600, 1, 5, 3, { rows: 0, columns: 0 });
  viewport.scrollBy(100, 100);

  expect(viewport.cellAt(50, 30)).toEqual({ row: 0, column: 0 });
  expect(viewport.rowsIn({ x: 48, y: 24, width: 752, height: 576 }, true)).toEqual({
    first: 0,
    count: 5,
  });
});
