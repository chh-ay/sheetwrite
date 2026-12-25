import { expect, it } from "bun:test";

import { withoutFormulas } from "../src/first-picture.js";
import { makeWorkbook } from "./fixtures.js";

it("has no picture for rows that a formula's results sort", () => {
  const workbook = makeWorkbook(2);
  const data = { rowCount: 1, columns: { a: [{ kind: "formula", src: "=1+1" } as const] } };
  expect(withoutFormulas({ workbook, data })).toBeDefined();

  const sheets = workbook.sheets.map((sheet) => ({
    ...sheet,
    sortKeys: [{ col: 0, ascending: true }],
  }));
  expect(withoutFormulas({ workbook: { ...workbook, sheets }, data })).toBeUndefined();
});
