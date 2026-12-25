import { expect, it } from "bun:test";

import { liveWorkbook } from "../src/figures/live-workbooks.js";
import { parseSheetFence } from "../src/lib/sheet-fence.js";

const META = 'label="Orders" rows=5';

it("a Markdown table is the sheet: its first line is row 1, formulas and numbers stay what they are", () => {
  const fence = parseSheetFence(
    META,
    ["| Item | Units |", "| ---- | ----: |", "| Pen \\| ink | 1.5 |", "| | =SUM(B2:B2) |", ""].join(
      "\n",
    ),
  );
  expect(fence).toEqual({
    label: "Orders",
    rows: 5,
    cells: [
      ["Item", "Units"],
      ["Pen | ink", "1.5"],
      ["", "=SUM(B2:B2)"],
    ],
  });

  const { workbook, data } = liveWorkbook(fence);
  expect(workbook.sheets[0]?.rowCount).toBe(5);
  expect(data.columns.column0).toEqual(["Item", "Pen | ink", null]);
  expect(data.columns.column1).toEqual(["Units", 1.5, { kind: "formula", src: "=SUM(B2:B2)" }]);
});

it("only the second line can be the rule under the first row; dashes elsewhere are cells", () => {
  const body = ["| - | - |", "| --- | --- |", "| - | - |"].join("\n");
  expect(parseSheetFence('label="Dashes"', body).cells).toEqual([
    ["-", "-"],
    ["-", "-"],
  ]);
});

it.each([
  ["no label", "rows=2", "| 1 |", "label="],
  ["a word it does not know", `${META} caption="Edit."`, "| 1 |", "caption"],
  ["rows of different length", META, "| 1 | 2 |\n| 3 |", "Row 2"],
  ["more cells than rows", 'label="Orders" rows=1', "| 1 |\n| 2 |", "rows=1"],
  ["a line that is no table", META, "1, 2", "1, 2"],
])("a sheet with %s fails the build and says why", (_, meta, body, message) => {
  expect(() => parseSheetFence(meta, body)).toThrow(message);
});
