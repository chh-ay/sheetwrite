import { expect, it } from "bun:test";

import { areasName } from "#grid/address";
import {
  type Area,
  areaBetween,
  cellArea,
  contains,
  enter,
  extendToTarget,
  page,
  type Selection,
  type SheetWithMerges,
  tab,
  withoutOverlaps,
} from "#grid/selection";

const area = (row: number, column: number, lastRow: number, lastColumn: number): Area =>
  areaBetween({ row, column }, { row: lastRow, column: lastColumn }, null);

const columns = (first: number, last: number): Area =>
  areaBetween({ row: 0, column: first }, { row: 0, column: last }, "columns");

const START = { version: "start", moveCount: 0 };

const selectionOf = (areas: readonly Area[]): Selection => ({
  areas,
  activeArea: areas.length - 1,
  activeCell: areas.at(-1)!.first,
  activeBlock: areaBetween(areas.at(-1)!.first, areas.at(-1)!.first, null),
  cameTo: areas.at(-1)!.first,
  corner: areas.at(-1)!.last,
  enterColumn: null,
  chosenAt: START,
});

const sheetOf = (
  rowCount: number,
  columnCount: number,
  merges: readonly Area[] = [],
): SheetWithMerges => ({
  id: "s",
  name: "S",
  rowCount,
  columnCount,
  merges,
  currentRegion: cellArea,
  dataEdge: (cell) => cell,
  lastFilledCell: () => null,
  firstScrolling: { row: 0, column: 0 },
  pageRows: 10,
});

const sets: readonly (readonly Area[])[] = [
  [area(1, 1, 3, 3), area(2, 2, 2, 2)],
  [area(1, 1, 3, 3), area(0, 0, 4, 4), area(2, 2, 6, 3)],
  [area(0, 0, 5, 1), area(0, 2, 5, 3), area(0, 0, 5, 3), area(5, 3, 7, 5)],
  [columns(2, 3), area(1, 1, 4, 4), columns(1, 2)],
];

it("walks through each selected cell once in a round, line by line in each area", () => {
  const sheet = sheetOf(9, 9);
  for (const areas of sets) {
    for (const along of ["rows", "columns"] as const) {
      const expected: string[] = [];
      for (const whole of areas) {
        for (let line = 0; line < 9; line++) {
          for (let place = 0; place < 9; place++) {
            const cell =
              along === "rows" ? { row: line, column: place } : { row: place, column: line };
            const isIn = whole.whole
              ? cell.column >= whole.first.column && cell.column <= whole.last.column
              : contains(whole, cell);
            const name = `${cell.row},${cell.column}`;
            if (isIn && !expected.includes(name)) expected.push(name);
          }
        }
      }

      for (const direction of [1, -1] as const) {
        const step = along === "rows" ? tab(direction) : enter(direction);
        const walked: string[] = [];
        let selection = selectionOf(areas);
        for (let count = 0; count < expected.length; count++) {
          selection = step(selection, sheet, START);
          walked.push(`${selection.activeCell.row},${selection.activeCell.column}`);
        }
        const inOrder = direction === 1 ? expected : expected.toReversed();
        const start = inOrder.indexOf(walked[0]!);
        expect(walked).toEqual([...inOrder.slice(start), ...inOrder.slice(0, start)]);
      }
    }
  }
});

it("comes to each merged cell once in a round, in every direction", () => {
  const merges = [area(1, 1, 2, 2), area(0, 4, 4, 4), area(4, 0, 4, 2), area(3, 5, 5, 6)];
  const uncovered: string[] = [];
  for (let row = 0; row < 6; row++) {
    for (let column = 1; column < 6; column++) {
      const merge = merges.find((one) => contains(one, { row, column }));
      if (!merge || (merge.first.row === row && merge.first.column === column)) {
        uncovered.push(`${row},${column}`);
      }
    }
  }

  for (const step of [enter(1), enter(-1), tab(1), tab(-1)]) {
    const walked: string[] = [];
    let selection = selectionOf([area(0, 1, 5, 5)]);
    for (let count = 0; count < uncovered.length; count++) {
      selection = step(selection, sheetOf(9, 9, merges), START);
      walked.push(`${selection.activeCell.row},${selection.activeCell.column}`);
    }
    expect(walked.toSorted()).toEqual(uncovered.toSorted());
  }
});

it("passes a hundred thousand covered cells at once", () => {
  const merges = Array.from({ length: 100_000 }, (_, row) => area(row, 0, row, 1));
  const sheet = sheetOf(1_048_576, 16_384, merges);
  const both = selectionOf([area(0, 0, 99_999, 1)]);
  expect(enter(-1)(both, sheet, START).activeCell).toEqual({ row: 99_999, column: 0 });
});

it("walks at once over millions of cells that an earlier area has had", () => {
  const sheet = sheetOf(1_048_576, 16_384);
  const selection = { ...selectionOf([columns(1, 16_383), columns(0, 16_383)]), activeArea: 0 };
  const start = { ...selection, activeCell: { row: 0, column: 1 } };
  expect(enter(-1)(start, sheet, START).activeCell).toEqual({ row: 1_048_575, column: 0 });
});

it("extends by a page beyond merged cells that are higher than one", () => {
  const sheet = sheetOf(200, 9, [area(30, 0, 85, 0)]);
  const active = { row: 50, column: 1 };
  const selection = {
    ...selectionOf([area(30, 0, 85, 1)]),
    activeCell: active,
    activeBlock: cellArea(active),
    cameTo: active,
  };
  const rowsAfter = (direction: 1 | -1): readonly [number, number] => {
    const { areas } = extendToTarget(page(direction))(selection, sheet, START);
    return [areas[0]!.first.row, areas[0]!.last.row];
  };
  expect(rowsAfter(-1)).toEqual([20, 85]);
  expect(rowsAfter(1)).toEqual([30, 95]);
});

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
