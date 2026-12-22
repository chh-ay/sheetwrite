import { beforeAll, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { Range } from "../src/types/coordinates.js";

beforeAll(async () => {
  await initSheetwrite();
});

const range = (sheet: string, rows: [number, number], cols: [number, number]): Range => ({
  sheet,
  start: { row: rows[0], col: cols[0] },
  end: { row: rows[1], col: cols[1] },
});

const cases: [string, string, Range, { sheet: string; row: number; col: number }][] = [
  [
    "a range that lost its last row",
    "=MATCH($C8,B1:B10)",
    range("a", [9, 10], [0, 1]),
    { sheet: "a", row: 2, col: 4 },
  ],
  [
    "a range that only the way back shortens",
    "=SUM(A3:B4)",
    range("a", [3, 5], [0, 1]),
    { sheet: "a", row: 6, col: 2 },
  ],
  [
    "a range whose first rows were pasted over",
    "=SUM(C3:C9)",
    range("b", [0, 1], [0, 0]),
    { sheet: "a", row: 2, col: 2 },
  ],
];

test.each(cases)("undo of a cut restores %s", (_name, src, block, to) => {
  const sheet = (id: string, name: string) => ({
    id,
    name,
    rowCount: 14,
    columns: [..."abcdefgh"].map((key) => ({
      key,
      header: key,
      width: 80,
      type: "general" as const,
    })),
  });
  const store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [sheet("a", "Data"), sheet("b", "Other")],
  });
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });
  const addr = { sheet: "a", row: 1, col: 5 };
  controller.commit([{ op: "set", addr, value: { kind: "formula", src } }], "api");

  expect(controller.commit([{ op: "moveCells", range: block, to }], "api").status).toBe("applied");
  controller.undo();
  expect(store.getFormula(addr)).toBe(src);

  controller.destroy();
  store.dispose();
});
