import { availableEngine } from "./engine.js";
import type { CellScalar } from "./types/cell.js";

/** `texts` in Excel's order; equal ones keep their places. */
export function sortTexts(texts: readonly string[]): string[] {
  // One call for all texts: a comparison per pair would cross into the engine each time.
  const ranks = availableEngine().textRanks([...texts]);
  return texts
    .map((text, index) => ({ text, rank: ranks[index] ?? 0 }))
    .sort((left, right) => left.rank - right.rank)
    .map(({ text }) => text);
}

/** `values` as Excel lists them: numbers, then texts, then logical values, then the blank. */
export function sortScalars(values: Iterable<CellScalar>): CellScalar[] {
  const numbers: number[] = [];
  const texts: string[] = [];
  const logicals: boolean[] = [];
  const blanks: null[] = [];
  for (const value of values) {
    if (typeof value === "number") numbers.push(value);
    else if (typeof value === "string") texts.push(value);
    else if (typeof value === "boolean") logicals.push(value);
    else blanks.push(null);
  }
  numbers.sort((left, right) => left - right);
  logicals.sort((left, right) => Number(left) - Number(right));
  return [...numbers, ...sortTexts(texts), ...logicals, ...blanks];
}
