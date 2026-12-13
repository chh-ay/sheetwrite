import { beforeAll, expect, it } from "bun:test";

import {
  initSheetwrite,
  type SheetSnapshot,
  type SheetVisibility,
  SheetwriteStore,
} from "@sheetwrite/core";
import { analyzeFormula } from "@sheetwrite/core/functions";
import { openFormulaEdit } from "@sheetwrite/core/testing";

import { openSyntax } from "../src/signals/syntax.js";

beforeAll(async () => {
  await initSheetwrite();
});

function sheet(
  id: string,
  name: string,
  order: number,
  visibility: SheetVisibility,
): SheetSnapshot {
  return {
    id,
    name,
    order,
    visibility,
    rowCount: 3,
    columns: [{ key: "a", header: "A", width: 100, type: "text" }],
    cells: [],
  };
}

/** The sheet names the syntax signal completes from `typed` in the Budget sheet. */
async function sheet_names(typed: string): Promise<string[]> {
  const store = SheetwriteStore.fromSnapshot({
    schemaVersion: 1,
    workbook: { activeSheet: "budget" },
    sheets: [
      sheet("budget", "Budget", 0, "visible"),
      sheet("ledger", "Ledger", 1, "visible"),
      sheet("payroll", "Payroll", 2, "hidden"),
      sheet("vault", "Vault", 3, "veryHidden"),
    ],
  });
  const edit = await openFormulaEdit(store, { sheet: "budget", row: 0, col: 0 });
  const analysis = analyzeFormula(typed, typed.length, edit.functions());
  return openSyntax(edit)
    .proposals(typed, analysis)
    .flatMap((proposal) => (proposal.reason === "sheetName" ? [proposal.formula] : []));
}

it("completes the names of visible sheets only, as the sheet tabs show them", async () => {
  expect(await sheet_names("=Led")).toEqual(["=Ledger!"]);
  // Hidden and very hidden sheets stay out of every list the UI shows; the formula bar too.
  expect(await sheet_names("=Pay")).toEqual([]);
  expect(await sheet_names("=Vau")).toEqual([]);
});

/** The brackets the syntax signal offers to close after `typed`, or `null` for none. */
async function closing(typed: string): Promise<string | null> {
  const store = SheetwriteStore.fromSnapshot({
    schemaVersion: 1,
    workbook: { activeSheet: "budget" },
    sheets: [sheet("budget", "Budget", 0, "visible")],
  });
  const edit = await openFormulaEdit(store, { sheet: "budget", row: 0, col: 0 });
  const analysis = analyzeFormula(typed, typed.length, edit.functions());
  const proposal = openSyntax(edit)
    .proposals(typed, analysis)
    .find((candidate) => candidate.reason.startsWith("close"));
  return proposal === undefined ? null : proposal.formula.slice(typed.length);
}

it("counts a call's arguments without the separators inside an array constant", async () => {
  const rows: readonly (readonly [string, string | null])[] = [
    // An array constant as a middle argument: MATCH still lacks its match type.
    ["=ABS(MATCH(2,{1,2,3}", null],
    ["=ABS(MATCH(2,{1,2;3,4}", null],
    ["=ABS(MATCH(2,{1,2,3},0", "))"],
    // Array constants inside nested calls.
    ["=ABS(ROUND(SUM({1,2,3}),MATCH(1,{1,2}", null],
    ["=ABS(ROUND(SUM({1,2,3}),MATCH(1,{1,2},0)", "))"],
    // Inside the array, no call can close yet.
    ["=ABS(MATCH(2,{1,2", null],
    // A string holding `{` or `,` is one value.
    ['=ABS(MATCH("a,{",{"a","b"}', null],
    ['=ABS(MATCH("a,{",{"a","b"},0', "))"],
  ];
  for (const [typed, expected] of rows)
    expect([typed, await closing(typed)]).toEqual([typed, expected]);
});
