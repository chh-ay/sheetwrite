import type { FormulaArgumentMetadata, FormulaFunctionMetadata } from "./types.js";

/**
 * How many arguments of `fn` before `repeating` already carry its name and a
 * number: 1 for `SORTBY`, whose `by_array1` comes before the ones that repeat.
 */
export function numberedBefore(
  fn: FormulaFunctionMetadata,
  repeating: FormulaArgumentMetadata,
): number {
  const [name = ""] = repeating.name.split(", ");
  return fn.arguments
    .slice(0, fn.arguments.indexOf(repeating))
    .filter((argument) => argument.name !== name && argument.name.replace(/\d+$/, "") === name)
    .length;
}

/**
 * `name` or `[optional]`, as Excel's function tooltips write one argument. A
 * repeating one is written as Excel writes it, `number1, [number2], …`, and
 * a repeating pair `criteria_range1, criteria1, [criteria_range2, criteria2], …`.
 */
export function argumentLabel(
  fn: FormulaFunctionMetadata,
  argument: FormulaArgumentMetadata,
): string {
  if (argument.repeating !== true) {
    return argument.optional === true ? `[${argument.name}]` : argument.name;
  }
  const names = argument.name.split(", ");
  const numbered = (number: number) => names.map((name) => `${name}${number}`).join(", ");
  const before = numberedBefore(fn, argument);
  if (before > 0) return `[${numbered(before + 1)}], …`;
  return `${numbered(1)}, [${numbered(2)}], …`;
}

/** `NAME(first, [optional], more...)`, as Excel's function tooltips write it. */
export function signature(fn: FormulaFunctionMetadata): string {
  return `${fn.name}(${fn.arguments.map((argument) => argumentLabel(fn, argument)).join(", ")})`;
}
