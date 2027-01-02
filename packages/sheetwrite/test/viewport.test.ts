import { expect, it } from "bun:test";

import { Viewport } from "#grid/viewport";

it("stays at the first cell of a sheet that is smaller than the grid", () => {
  const viewport = new Viewport(
    { width: 800, height: 600, pixelRatio: 1 },
    { rows: 0, columns: 0 },
  );
  viewport.showSheet({ id: "large", name: "Large", rowCount: 2_000, columnCount: 100 });
  viewport.scrollBy(500, 500);
  viewport.showSheet({ id: "small", name: "Small", rowCount: 5, columnCount: 3 });
  viewport.scrollBy(100, 100);

  expect(viewport.cellNear({ x: 50, y: 30 })).toEqual({ row: 0, column: 0 });
  expect(viewport.rowsIn({ x: 48, y: 24, width: 752, height: 576 }, true)).toEqual({
    first: 0,
    count: 5,
  });
});
