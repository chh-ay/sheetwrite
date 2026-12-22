import { beforeAll, describe, expect, it } from "bun:test";

import { analyzeFormula } from "../src/formula-analysis.js";
import { formulaEntry } from "../src/formula-syntax.js";
import type { FormulaFunctionMetadata } from "../src/functions/types.js";
import { initSheetwrite } from "../src/index.js";

const value = { name: "value", types: ["scalar"] } as const;

const FUNCTIONS: readonly FormulaFunctionMetadata[] = [
  {
    name: "SUM",
    description: "Adds numbers.",
    arguments: [{ name: "number", types: ["scalar"], repeating: true }],
    returnKind: "scalar",
  },
  {
    name: "SUMIF",
    description: "Adds numbers that meet a test.",
    arguments: [
      { name: "range", types: ["range"] },
      { name: "criteria", types: ["scalar"] },
      { name: "sumRange", types: ["range"], optional: true },
    ],
    returnKind: "scalar",
  },
  {
    name: "IF",
    description: "Picks a value.",
    arguments: [
      { name: "logicalTest", types: ["scalar"] },
      { name: "valueIfTrue", types: ["scalar"], optional: true },
      { name: "valueIfFalse", types: ["scalar"], optional: true },
    ],
    returnKind: "scalar",
  },
  {
    name: "LET",
    description: "Names values.",
    arguments: [
      { name: "nameAndValue", types: ["name"], repeating: true },
      { name: "calculation", types: ["scalar"] },
    ],
    returnKind: "scalar",
  },
  {
    name: "LAMBDA",
    description: "Makes a function.",
    arguments: [{ name: "parameterOrCalculation", types: ["name"], repeating: true }],
    returnKind: "scalar",
  },
  { name: "ROUND", description: "Rounds.", arguments: [value, value], returnKind: "scalar" },
];

beforeAll(async () => {
  await initSheetwrite();
});

/** The analysis with the cursor at the `|` in `marked`. */
function at(marked: string) {
  const cursor = marked.indexOf("|");
  if (cursor < 0) throw new Error("mark the cursor with |");

  return analyzeFormula(marked.replace("|", ""), cursor, FUNCTIONS);
}

function messages(text: string): string[] {
  return analyzeFormula(text, text.length, FUNCTIONS).diagnostics.map((entry) => entry.message);
}

describe("analyzeFormula: completion", () => {
  it("offers nothing inside strings, after a sheet qualifier or for unmatched names", () => {
    expect(at('="su|"').completion).toBeNull();
    expect(at("=Sheet1!SU|").completion).toBeNull();
    expect(at("=A1:SU|").completion).toBeNull();
    expect(at("=ZZ|").completion).toBeNull();
  });

  it("lists the functions workbooks call most first, then longer names first", () => {
    const listed = (marked: string) => at(marked).completion?.matches.map((item) => item.name);
    // SUM is the function workbooks call most; SUMIF, LET and LAMBDA have no count.
    expect(listed("=su|")).toEqual(["SUM", "SUMIF"]);
    expect(listed("=l|")).toEqual(["LAMBDA", "LET"]);
  });

  it("lists defined names and tables, table columns after [ and argument values", () => {
    const vlookup: FormulaFunctionMetadata = {
      name: "VLOOKUP",
      description: "Looks up a value.",
      arguments: [
        value,
        value,
        value,
        {
          ...value,
          choices: [
            { value: "TRUE", description: "Approximate match" },
            { value: "FALSE", description: "Exact match" },
          ],
        },
      ],
      returnKind: "scalar",
    };
    const names = {
      names: ["SalesUnits"],
      tables: [{ name: "Sales", columns: ["Region", "Amount", "Cost # 1"] }],
      cellTable: "Sales",
    };
    const list = (marked: string) =>
      analyzeFormula(
        marked.replace("|", ""),
        marked.indexOf("|"),
        [vlookup],
        names,
      ).completion?.matches.map((item) => `${item.kind} ${item.insert}`) ?? null;

    expect(list("=sal|")).toEqual(["name SalesUnits", "table Sales"]);
    expect(list("=sales|")).toEqual(["table Sales", "name SalesUnits"]);
    expect(list("=Sales[|")).toEqual(["column Region", "column Amount", "column Cost '# 1"]);
    expect(list("=Sales[Cost '#|")).toEqual(["column Cost '# 1"]);
    expect(list("=Sales[a|")).toEqual(["column Amount"]);
    expect(list("=Sales[[|")).toEqual([
      "column #All",
      "column #Data",
      "column #Headers",
      "column #Totals",
      "column #This Row",
    ]);
    expect(list("=[R|")).toEqual(["column Region"]);
    expect(list("=VLOOKUP(A1,A1:B3,2,|")).toEqual(["choice TRUE", "choice FALSE"]);
    expect(list("=VLOOKUP(A1,A1:B3,2, f|")).toEqual(["choice FALSE"]);
    expect(list("=VLOOKUP(A1,A1:B3,2,FALSE|")).toBeNull();
  });
});

describe("analyzeFormula: references", () => {
  it("finds cells, ranges, whole columns and rows with sheet names", () => {
    const { references } = analyzeFormula("=A1+$B$2:C3+'It''s'!D:E+Data!2:4", 0, FUNCTIONS);
    expect(references.map(({ sheet, start, end }) => ({ sheet, start, end }))).toEqual([
      { sheet: null, start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
      { sheet: null, start: { row: 1, col: 1 }, end: { row: 2, col: 2 } },
      { sheet: "It's", start: { row: 0, col: 3 }, end: { row: 1_048_575, col: 4 } },
      { sheet: "Data", start: { row: 1, col: 0 }, end: { row: 3, col: 16_383 } },
    ]);
  });
});

describe("analyzeFormula: diagnostics", () => {
  it("reports what the engine's parser rejects", () => {
    // The parser calls a LAMBDA result at once.
    expect(messages("=LAMBDA(x, x + 1)(2)")).toEqual([]);
    expect(messages("=1 2")).toEqual(["This is not expected here."]);
  });

  it("reports unknown functions, wrong argument counts and values where a reference must be", () => {
    expect(messages("=NOPE(1)")).toEqual(["NOPE is not a known function. The cell shows #NAME?."]);
    expect(messages("=ROUND(1)")).toEqual(["ROUND needs at least 2 arguments."]);
    expect(messages("=ROUND(1, 2, 3)")).toEqual(["ROUND takes at most 2 arguments."]);
    expect(messages("=ROUND()")).toEqual(["ROUND needs at least 2 arguments."]);
    expect(messages("=_xlfn.FUTURE(1)")).toEqual([]);
    // Excel refuses these at entry: the argument must be a reference. The
    // test's function list leaves COUNTIF and ROW out, so they are also unknown.
    expect(messages('=COUNTIF(1/0,">1")')).toContain(
      "COUNTIF needs a reference here, such as A1:A10, not a value.",
    );
    expect(messages("=ROW(1)")).toContain(
      "ROW needs a reference here, such as A1:A10, not a value.",
    );
  });
});

describe("formulaEntry", () => {
  const refused = (text: string) => typeof formulaEntry(text) !== "string";

  it("refuses a value where Excel's function takes only a reference", () => {
    // Excel removes each of these from a workbook it opens.
    for (const text of [
      "=ISFORMULA(1)",
      "=FORMULATEXT(1/0)",
      "=RANK(3.5,{7;3.5;1},1)",
      "=RANK.AVG(94,{89,94,97})",
      '=DSUM(1/0,"Profit",K1:K2)',
    ]) {
      expect({ text, refused: refused(text) }).toEqual({ text, refused: true });
    }
    for (const text of ["=ISFORMULA(A1)", "=RANK(3.5,A1:A3,1)", '=DSUM(E1:I7,"Profit",K1:K2)']) {
      expect({ text, refused: refused(text) }).toEqual({ text, refused: false });
    }
  });

  it("refuses a LAMBDA parameter that is not a name", () => {
    expect(refused("=LAMBDA(1/0,1)")).toBe(true);
    expect(refused("=LAMBDA(C1:C2,1)")).toBe(true);
    expect(refused("=LAMBDA(x,x+1)(2)")).toBe(false);
  });

  it("refuses a union with a value beside the comma", () => {
    expect(refused("=SUM((C1,1/0))")).toBe(true);
    expect(refused("=SUM((C1,C2))")).toBe(false);
    expect(refused("=INDEX((C1,C2),1,1,2)")).toBe(false);
    expect(refused("=LAMBDA(a,b,a+b)(1,2)")).toBe(false);
  });
});
