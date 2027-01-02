import { expect, it } from "bun:test";

import { fitNumbers, type PaintedCell } from "#grid/paint/fit-numbers";
import type { Pen } from "#grid/paint/pen";
import { KIND_NUMBER } from "#grid/paint/shown-cells";

/** In this font a 4 is as wide as two zeros, as in some script fonts. */
const pen = {
  roomIn: () => 100,
  widthOf: (text: string) => [...text].reduce((width, sign) => width + (sign === "4" ? 20 : 10), 0),
} as unknown as Pen;

const cellWith = (value: number, generalLocale: string | null): PaintedCell => ({
  box: { x: 0, y: 0, width: 110, height: 21 },
  look: { fontSize: 20 } as PaintedCell["look"],
  kind: KIND_NUMBER,
  text: String(value),
  value,
  generalLocale,
  isCovered: false,
});

it("never lets a sign or a digit run out of the cell, in any font", () => {
  const places: number[] = [];
  const cells = [cellWith(-4444444, ""), cellWith(-1000000, ""), cellWith(-4444444, null)];
  const [negative, zeros, styled] = fitNumbers(cells, pen, (asked) => {
    places.push(...asked.places);
    return asked.places.map((count) => (count < 5 ? "-4E+6" : `-4.${"4".repeat(count - 5)}E+6`));
  })!;
  expect(negative?.text).toBe("-4.4E+6");
  expect(zeros?.text).toBe("-1000000");
  expect(styled?.text).toBe("#".repeat(10));
  expect(places).toEqual([6]);
});

it("shows # when not even the shortest text fits", () => {
  const shorten = ({ places }: { places: number[] }) => places.map(() => "-444444");
  const [cell] = fitNumbers([cellWith(-4444444, "")], pen, shorten)!;
  expect(cell?.text).toBe("#".repeat(10));
});
