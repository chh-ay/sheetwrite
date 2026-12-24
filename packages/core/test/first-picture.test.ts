import { expect, it } from "bun:test";

import { withoutFormulas } from "../src/first-picture.js";
import type { CellValue, ConditionalFormatRule, WorkbookSnapshot } from "../src/types.js";
import { makeWorkbook } from "./fixtures.js";

const literal = (value: number): CellValue => ({ kind: "literal", value });
const formula = (src: string): CellValue => ({ kind: "formula", src });
const WAITING = "=SUMPRODUCT((A1:A9=1)*1)";

/** Two sheets: a waiting formula, and cells that read it directly, by a sum, by a name and from the other sheet. */
function chain(): WorkbookSnapshot {
  const sheet = (id: string, order: number, values: [CellValue, number?][]) => ({
    id,
    name: id,
    order,
    rowCount: 9,
    columns: [{ key: "a", header: "A", width: 90 }],
    cells: [
      {
        startRow: 0,
        startCol: 0,
        rowCount: values.length,
        colCount: 1,
        cells: values.map(([value, saved], rowOffset) => ({
          rowOffset,
          colOffset: 0,
          value,
          ...(saved === undefined ? {} : { saved: { kind: "literal" as const, value: saved } }),
        })),
      },
    ],
  });
  const rule: ConditionalFormatRule = {
    range: { sheet: "one", start: { row: 0, col: 0 }, end: { row: 8, col: 0 } },
    when: { kind: "lessThan", value: 1 },
    style: { font: { bold: true } },
  };
  return {
    schemaVersion: 2,
    workbook: { activeSheet: "one" },
    sheets: [
      {
        ...sheet("one", 0, [
          [literal(5)],
          [formula(WAITING), 777],
          [formula("=A2*2")],
          [formula("=SUM(A1:A2)")],
          [formula("=Total+1")],
        ]),
        conditionalFormats: [rule],
      },
      sheet("two", 1, [[formula("=one!A2+1"), 778], [literal(6)]]),
    ],
  };
}

it("leaves no formula that could calculate with the empty cell of a waiting one", () => {
  const snapshot = chain();
  const picture = withoutFormulas({ snapshot })?.snapshot as WorkbookSnapshot;

  const values = picture.sheets.map((sheet) =>
    sheet.cells.flatMap((block) => block.cells.map((cell) => cell.value)),
  );
  const empty: CellValue = { kind: "literal", value: null };
  expect(values).toEqual([
    [literal(5), literal(777), empty, empty, empty],
    [literal(778), literal(6)],
  ]);
  expect(snapshot).toEqual(chain());
});

it("leaves out what reads cells to show something of its own", () => {
  const picture = withoutFormulas({ snapshot: chain() })?.snapshot as WorkbookSnapshot;
  expect(picture.sheets.some((sheet) => "conditionalFormats" in sheet)).toBe(false);
});

it("has no picture for rows that a formula's results sort or hide", () => {
  const snapshot = chain();
  const [first] = snapshot.sheets;
  if (first) first.sortKeys = [{ col: 0, ascending: true }];
  expect(withoutFormulas({ snapshot })).toBeUndefined();
});

it("needs none for a sheet without formulas", () => {
  const data = { rowCount: 2, columns: { a: new Float64Array([1, 2]) } };
  expect(withoutFormulas({ workbook: makeWorkbook(2), data })).toBeUndefined();
});
