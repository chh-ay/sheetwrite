import { beforeAll, describe, expect, it } from "bun:test";

import { analyzeFormula } from "../src/formula-analysis.js";
import {
  argumentFields,
  argumentMeanings,
  argumentSpan,
  callText,
  closeCalls,
  type EditedCall,
  readCall,
  withArgument,
  withoutEmptyEnd,
} from "../src/function-arguments.js";
import type { FormulaFunctionMetadata } from "../src/functions/types.js";
import { initSheetwrite } from "../src/index.js";

beforeAll(async () => {
  await initSheetwrite();
});

function call_in(text: string, name: string): EditedCall {
  const call = readCall(text, analyzeFormula(text, 0, []).tokens, text.indexOf(name));
  if (call === null) throw new Error(`no call of ${name} in ${text}`);
  return call;
}

function function_with(
  ...args: {
    name: string;
    description?: string;
    pairDescription?: string;
    optional?: true;
    repeating?: true;
    paired?: true;
  }[]
): FormulaFunctionMetadata {
  return {
    name: "F",
    description: "",
    arguments: args.map((argument) => ({ types: ["any"], ...argument })),
    returnKind: "any",
  };
}

describe("one call of a formula", () => {
  it("changes one argument and leaves the text around it as it was written", () => {
    const text = '=IF(\n  A1>1,\n  SUM(B1,{1,2}), "a,b")+1';

    expect(callText(withArgument(call_in(text, "IF"), 0, "C3"))).toBe(
      '=IF(C3,\n  SUM(B1,{1,2}), "a,b")+1',
    );
    expect(callText(withArgument(call_in(text, "SUM"), 1, "D4"))).toBe(
      '=IF(\n  A1>1,\n  SUM(B1,D4), "a,b")+1',
    );
  });

  it("adds the commas a later argument needs, and drops them again when it stays empty", () => {
    const call = call_in("=VLOOKUP(A1)", "VLOOKUP");

    expect(callText(withArgument(call, 3, "FALSE"))).toBe("=VLOOKUP(A1,,,FALSE)");
    const opened = withArgument(call, 1, "");
    expect(callText(opened)).toBe("=VLOOKUP(A1,)");
    expect(callText(withoutEmptyEnd(opened, 1))).toBe("=VLOOKUP(A1)");
    expect(callText(withoutEmptyEnd(opened, 2))).toBe("=VLOOKUP(A1,)");
  });

  it("points at an argument without the spaces around it, so a picked cell replaces only its text", () => {
    const call = call_in("=IF(A1, B2 ,C3)", "IF");

    const { from, to } = argumentSpan(call, 1);
    expect(callText(call).slice(from, to)).toBe("B2");
  });

  it("points behind the last argument for one the call lacks, with the commas a picked cell needs", () => {
    const call = call_in("=VLOOKUP(A1)", "VLOOKUP");

    expect(argumentSpan(call, 3)).toEqual({ from: 11, to: 11, commas: ",,," });
    expect(argumentSpan(call, 0)).toEqual({ from: 9, to: 11, commas: "" });
  });

  it.each([
    ["=SUM(", "=SUM()"],
    ["=IF(1,SUM(A1", "=IF(1,SUM(A1))"],
    ['=LEN("(")', '=LEN("(")'],
  ])("closes the calls of %s", (text, closed) => {
    expect(closeCalls(text, analyzeFormula(text, 0, []).tokens)).toBe(closed);
  });
});

describe("the fields of a call", () => {
  const names = (fn: FormulaFunctionMetadata, filled: number) =>
    argumentFields(fn, filled).map((field) => `${field.name}${field.required ? "!" : ""}`);

  it("shows one more field than is filled for an argument that repeats", () => {
    const sum = function_with({ name: "number", repeating: true });

    expect(names(sum, 1)).toEqual(["number1!", "number2"]);
    expect(names(sum, 3)).toEqual(["number1!", "number2", "number3", "number4"]);
    expect(names(sum, 255)).toHaveLength(255);
  });

  it("goes on numbering after arguments the function names one by one", () => {
    const aggregate = function_with(
      { name: "ref1" },
      { name: "ref2", optional: true },
      { name: "ref", repeating: true, optional: true },
    );

    expect(names(aggregate, 3)).toEqual(["ref1!", "ref2", "ref3", "ref4"]);
  });

  it("keeps a value and its meaning on one line", () => {
    const lookup = function_with({ name: "mode", description: "0 = exact, 2 = with * and ?." });

    expect(argumentMeanings(lookup, 0)[0]?.description).toBe(
      "0\u00A0=\u00A0exact, 2\u00A0=\u00A0with\u00A0* and\u00A0?.",
    );
  });

  it("explains each part of a pair, and the last argument where it can end the call", () => {
    const let_function = function_with(
      {
        name: "name, name_value",
        description: "A name.",
        pairDescription: "Its value.",
        repeating: true,
        paired: true,
      },
      { name: "calculation", description: "The result." },
    );
    const meanings = (index: number) =>
      argumentMeanings(let_function, index).map((meant) => `${meant.name}: ${meant.description}`);

    expect(meanings(0)).toEqual(["name1: A name."]);
    expect(meanings(1)).toEqual(["name_value1: Its value."]);
    expect(meanings(2)).toEqual(["name2: A name.", "calculation: The result."]);
    expect(meanings(3)).toEqual(["name_value2: Its value."]);
  });

  it("shows whole pairs, each part under its own name", () => {
    const sumifs = function_with(
      { name: "sum_range" },
      { name: "criteria_range, criteria", repeating: true, paired: true },
    );

    expect(names(sumifs, 1)).toEqual(["sum_range!", "criteria_range1!", "criteria1!"]);
    expect(names(sumifs, 3)).toEqual([
      "sum_range!",
      "criteria_range1!",
      "criteria1!",
      "criteria_range2",
      "criteria2",
    ]);
  });
});
