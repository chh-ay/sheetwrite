// The numbers that the engine's CSV exports use for settings and answers, by
// position in these lists.

import type { SheetwriteErrorOperation } from "../errors.js";
import type { CsvColumnType, CsvEncoding, CsvReadReport } from "../types/csv.js";
import { invalidOption } from "./csv-errors.js";

export const ENCODINGS: readonly CsvEncoding[] = ["utf-8", "utf-16le", "utf-16be", "windows-1252"];

export const DELIMITER_SOURCES: readonly CsvReadReport["delimiterFrom"][] = [
  "given",
  "sep-line",
  "rows-agree",
  "guessed",
  "none",
];

export const ENCODING_SOURCES: readonly CsvReadReport["encodingFrom"][] = [
  "given",
  "byte-order-mark",
  "content",
  "guessed",
];

export const COLUMN_REQUESTS: readonly (CsvColumnType | "auto" | "skip")[] = [
  "auto",
  "text",
  "number",
  "date",
  "boolean",
  "skip",
];

/** What the engine's writer needs to know, in its own numbers. */
export interface CsvExportSettings {
  /** An ASCII code. */
  readonly delimiter: number;

  /** A place in {@link ENCODINGS}. */
  readonly encoding: number;
  readonly hasLineFeedOnly: boolean;
  readonly hasMark: boolean;

  /** 0 for values, 1 for the text the cells show, 2 for formulas. */
  readonly content: number;
  readonly prefixFormulaLikeText: boolean;
}

/** Places of one problem: how many, and the first few. */
export interface Occurrences {
  readonly count: number;
  readonly places: readonly { readonly row: number; readonly column: number }[];
}

/** Reads the engine's packed answers from front to back. */
export class NumberReader {
  private at = 0;

  constructor(private readonly numbers: Uint32Array) {}

  get isAtEnd(): boolean {
    return this.at >= this.numbers.length;
  }

  next(): number {
    return this.numbers[this.at++] ?? 0;
  }

  occurrences(): Occurrences {
    const count = this.next();
    const places = Array.from({ length: this.next() }, () => ({
      row: this.next(),
      column: this.next(),
    }));
    return { count, places };
  }
}

/** The place of `value` in `choices`; an option that is none of them is refused. */
export function choiceNumber<Choice extends string>(
  operation: SheetwriteErrorOperation,
  option: string,
  value: Choice,
  choices: readonly Choice[],
): number {
  const place = choices.indexOf(value);
  if (place < 0) {
    const names = choices.map((choice) => JSON.stringify(choice)).join(", ");
    throw invalidOption(operation, option, `must be one of ${names}`);
  }

  return place;
}

/** The ASCII code of the option `delimiter`. */
export function delimiterCode(operation: SheetwriteErrorOperation, delimiter: string): number {
  const code = delimiter.charCodeAt(0);
  const separates = delimiter.length === 1 && code > 0 && code < 0x80;
  if (!separates || '"\r\n'.includes(delimiter)) {
    throw invalidOption(operation, "delimiter", "must be one ASCII character, and no quote");
  }

  return code;
}
