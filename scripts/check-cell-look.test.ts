import { expect, it } from "bun:test";
import { join, resolve } from "node:path";

import { findColumnReads } from "./check-cell-look.js";

const CORE = resolve(import.meta.dirname, "../packages/core");
const FILE = "merge-command.ts";

it("finds a column's look read by any name, and leaves a cell's own style alone", async () => {
  const source = `
import type { CellStyle, Column } from "./types/cell.js";
export function shown(sheet: { columns: Column[] }, own: CellStyle | undefined, patch: Partial<Column>) {
  const by_index = own?.numberFormat ?? sheet.columns[3]?.numberFormat;
  const { cellStyle: under } = sheet.columns[0]!;
  const changed = patch.cellStyle;
  const own_format = own?.numberFormat;
  return { by_index, under, changed, own_format, width: sheet.columns[0]?.width };
}
`;

  const found = await findColumnReads(
    join(CORE, "tsconfig.json"),
    new Map([[join(CORE, "src", FILE), source]]),
  );

  const lines = found.filter((line) => line.includes(FILE));
  expect(lines.map((line) => Number(line.split(":")[1]))).toEqual([4, 5, 6]);
});
