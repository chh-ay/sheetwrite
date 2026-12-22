// Cells that the host passes in, as columnar data or pages of a data source.
// The column says what its texts are, and the engine reads them all at once.

import { cellA1, colToA1 } from "./a1.js";
import { CellTexts } from "./cell-texts.js";
import { ENTRY_BOOLEAN, ENTRY_NUMBER, readColumnTexts } from "./number-texts.js";
import { referenceSheetName } from "./sheet-reference.js";
import type { CellFormat, CellScalar, CellValue } from "./types/cell.js";
import type { Problem } from "./types/problem.js";

/** A value of host data; a `{ kind: "literal" }` one is unwrapped. */
export type HostValue = CellScalar | Exclude<CellValue, { kind: "literal" }> | undefined;

type TypedColumn = "number" | "currency" | "date";

const HOLDS: Readonly<Record<TypedColumn, string>> = {
  number: "numbers",
  currency: "amounts",
  date: "dates",
};

const HINTS: Readonly<Record<TypedColumn, string>> = {
  number: "Pass numbers, or text such as 1234.5 or 1,234.50; or give the column the type `text`.",
  currency:
    "Pass numbers, or text such as 1234.5 or $1,234.50; or give the column the type `text`.",
  date: "Pass text such as 2026-01-15 or 2026-01-15T09:30:00, or a date serial; or give the column the type `text`.",
};

/** Most places that a {@link Problem} names. */
const PLACES = 10;
const EXAMPLE_LENGTH = 40;

function is_typed(type: CellFormat): type is TypedColumn {
  return type === "number" || type === "currency" || type === "date";
}

/** What a text is without its column's help: blank, a boolean or itself. */
function untyped_value(text: string): CellScalar {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  if (trimmed.length === 4 && trimmed.toUpperCase() === "TRUE") return true;
  if (trimmed.length === 5 && trimmed.toUpperCase() === "FALSE") return false;
  return text;
}

/**
 * Replaces the texts among `values`, the cells of one column, by what they
 * are in a column of `type`. A text that doesn't fit stays. One that starts
 * with `=` is no formula, so host data can't run anything.
 */
export function readHostTexts(values: HostValue[], type: CellFormat): void {
  const typed = is_typed(type);
  const places: number[] = [];
  const texts: string[] = [];
  for (let index = 0; index < values.length; index++) {
    const value = values[index];
    if (typeof value !== "string") continue;

    if (typed) {
      places.push(index);
      texts.push(value.trim());
    } else {
      values[index] = untyped_value(value);
    }
  }

  if (texts.length === 0) return;

  const read = readColumnTexts(CellTexts.from(texts), type === "date");
  for (let index = 0; index < places.length; index++) {
    const kind = read[2 * index];
    const number = read[2 * index + 1] ?? 0;
    const place = places[index]!;
    if (kind === ENTRY_NUMBER) values[place] = number;
    else if (kind === ENTRY_BOOLEAN) values[place] = number === 1;
    else if (texts[index] === "") values[place] = null;
  }
}

/** The texts of one column that don't fit its type. */
export class UnreadTexts {
  private count = 0;
  private example = "";
  private readonly rows: number[] = [];

  constructor(private readonly type: CellFormat) {}

  /** Counts `value`, the cell of `row` after {@link readHostTexts}, if it is such a text. */
  note(value: HostValue, row: number): void {
    if (typeof value !== "string" || !is_typed(this.type)) return;

    if (this.count === 0) this.example = value;
    if (this.count < PLACES) this.rows.push(row);
    this.count += 1;
  }

  /** What to tell the host about column `col` of the sheet named `sheet`. */
  problem(sheet: string, col: number): Problem | undefined {
    if (this.count === 0 || !is_typed(this.type)) return undefined;

    const places = this.rows.map((row) => `${referenceSheetName(sheet)}!${cellA1(row, col)}`);
    const example =
      this.example.length > EXAMPLE_LENGTH
        ? `${this.example.slice(0, EXAMPLE_LENGTH)}…`
        : this.example;
    return {
      code: "not-converted",
      severity: "warning",
      at: places[0]!,
      ...(this.count > 1 ? { count: this.count, places } : {}),
      message: `Column ${colToA1(col)} holds ${HOLDS[this.type]}, but ${JSON.stringify(example)} isn't one and stays text.`,
      hint: HINTS[this.type],
    };
  }
}

/** Tells a developer about a problem that no one listens for. */
export function warnDataProblem({ at, count, message, hint }: Problem): void {
  const others = count === undefined ? "" : ` (${count} cells)`;
  console.warn(`Sheetwrite: ${at}${others}: ${message} ${hint}`);
}
