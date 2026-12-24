import { beforeAll, expect, test } from "bun:test";

import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp } from "../src/types/document.js";
import { area, at, column, formula } from "./full-document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const SPILL = formula(at("a", 0, 1), "=SEQUENCE(4)");
const SPILL_OF_D1 = formula(at("a", 0, 1), "=SEQUENCE(D1)");
const set_d1 = (value: number): DocumentOp => ({
  op: "set",
  addr: at("a", 0, 3),
  value: { kind: "literal", value },
});
const merge = (r0: number, c0: number, r1: number, c1: number): DocumentOp => ({
  op: "addMerge",
  sheet: "a",
  merge: { r0, c0, r1, c1 },
});
const RULE: DocumentOp = {
  op: "setValidationRule",
  sheet: "a",
  rule: {
    id: "rule",
    range: area("a", 2, 1, 3, 1),
    condition: { kind: "custom", formula: "=B3>100" },
    policy: "reject",
  },
};
const PROTECTED: DocumentOp = {
  op: "setProtectedRange",
  sheet: "a",
  protectedRange: { id: "inputs", ranges: [area("a", 2, 1, 3, 1)] },
};

// Recorded in Excel 16.0.20625, Dec 24, 2026: B1 holds =SEQUENCE(4), or =SEQUENCE(D1) where
// the spill grows. For protection, B3:B4 were locked cells of a protected sheet, also with a
// range that is open to everyone or asks for a password.
test.each([
  ["a merge at B3:C3, then the spill", [merge(2, 1, 2, 2), SPILL], ["#SPILL!", null, null, null]],
  ["the spill, then a merge at B3:C3", [SPILL, merge(2, 1, 2, 2)], ["#SPILL!", null, null, null]],
  ["a formula in the merge B1:C1", [merge(0, 1, 0, 2), SPILL], ["#SPILL!", null, null, null]],
  ["a validation rule on B3:B4, then the spill", [RULE, SPILL], [1, 2, 3, 4]],
  ["the spill, then a validation rule on B3:B4", [SPILL, RULE], [1, 2, 3, 4]],
  ["a protected range at B3:B4, then the spill", [PROTECTED, SPILL], [1, 2, 3, 4]],
  [
    "a protected range at B3:B4, then a spill that grows into it",
    [PROTECTED, set_d1(1), SPILL_OF_D1, set_d1(4)],
    [1, 2, 3, 4],
  ],
  [
    "the spill, then a protected range at B3:B4, and it shrinks and grows again",
    [set_d1(4), SPILL_OF_D1, PROTECTED, set_d1(2), set_d1(4)],
    [1, 2, 3, 4],
  ],
])("%s", (_what, operations, shown) => {
  const columns = [column("a"), column("b"), column("c"), column("d")];
  const store = new SheetwriteStore(
    { activeSheet: "a", sheets: [{ id: "a", name: "One", rowCount: 10, columns }] },
    undefined,
    { protectionResolver: () => "allow" },
  );

  for (const operation of operations) {
    expect(store.applyTransaction({ patches: [operation] }).status).toBe("applied");
  }

  expect([0, 1, 2, 3].map((row) => store.getCell(at("a", row, 1)).resolved ?? null)).toEqual(shown);
  store.dispose();
});
