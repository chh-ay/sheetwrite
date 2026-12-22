/** A defined name as the engine takes it. */
export interface EngineName {
  readonly name: string;
  /** The handle of the sheet that sees the name; the whole workbook without one. */
  readonly scope?: number | undefined;
  /** A formula with its `=`, or the range the name stands for. */
  readonly target: string | EngineNameRange;
}

/** The cells a name stands for, on the sheet with this handle. */
export interface EngineNameRange {
  readonly sheet: number;
  readonly start: { readonly row: number; readonly col: number };
  readonly end: { readonly row: number; readonly col: number };
}

/** The engine call that sets names; `CellStore` implements it. */
export interface NameEngine {
  setNames(strings: string[], numbers: Int32Array): Uint32Array;
}

/** Why the engine left a name out. */
export type NameRefusal = "spelling" | "table" | "sheet" | "formula" | "range";

/** The reasons by the engine's code for them, which counts from 1. */
const REFUSALS: readonly NameRefusal[] = ["spelling", "table", "sheet", "formula", "range"];
const NUMBERS_PER_NAME = 6;
/** Stands for "the whole workbook" as a scope, and for "a formula" as a range's sheet. */
const NO_SHEET = -1;

/**
 * Sets `names` in one engine call, which binds and recalculates once. The
 * engine leaves out a name it can't take and sets the others; the result has
 * the reason for each one left out, by its place in `names`.
 */
export function setEngineNames(
  engine: NameEngine,
  names: readonly EngineName[],
): Map<number, NameRefusal> {
  const refused = new Map<number, NameRefusal>();
  if (names.length === 0) return refused;

  const strings: string[] = [];
  const numbers = new Int32Array(names.length * NUMBERS_PER_NAME);
  for (const [index, { name, scope = NO_SHEET, target }] of names.entries()) {
    const at = index * NUMBERS_PER_NAME;
    numbers[at] = scope;
    if (typeof target === "string") {
      strings.push(name, target);
      numbers[at + 1] = NO_SHEET;
      continue;
    }

    const { sheet, start, end } = target;
    strings.push(name, "");
    numbers.set([sheet, start.row, start.col, end.row, end.col], at + 1);
  }

  const pairs = engine.setNames(strings, numbers);
  for (let at = 0; at < pairs.length; at += 2) {
    refused.set(pairs[at]!, REFUSALS[pairs[at + 1]! - 1]!);
  }
  return refused;
}

/** `reason` as the end of a sentence about the name. */
export function nameRefusalText(reason: NameRefusal): string {
  switch (reason) {
    case "spelling":
      return "formulas can't use it as a name";
    case "table":
      return "a table has the same name";
    case "sheet":
      return "its sheet is not in the workbook";
    case "formula":
      return "its formula doesn't parse, or refers to a sheet the workbook doesn't have";
    case "range":
      return "its range ends outside the sheet";
  }
}
