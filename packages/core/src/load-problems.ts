// What loading found wrong with a store's data.

import { cellA1, colToA1 } from "./a1.js";
import { referenceSheetName } from "./sheet-reference.js";
import type { SheetId } from "./types/coordinates.js";
import type { DataColumnType } from "./types/data.js";
import type { Sheet } from "./types/document.js";
import type { Problem } from "./types/problem.js";

/** Most places that a {@link Problem} names. */
const PLACES = 10;
const EXAMPLE_LENGTH = 40;

export const COLUMN_HOLDS: Readonly<Record<DataColumnType, string>> = {
  number: "numbers",
  date: "dates",
};

const HINTS: Readonly<Record<DataColumnType, string>> = {
  number:
    "Pass numbers, or text such as 1234.5 or $1,234.50; or leave the column out of `columnTypes`.",
  date: "Pass text such as 2026-01-15 or 2026-01-15T09:30:00, or a date serial; or leave the column out of `columnTypes`.",
};

/** The texts that don't fit the type of a column, in one load of its rows from `start` to `end`. */
export class UnreadTexts {
  readonly rows: number[] = [];
  example = "";

  constructor(
    readonly type: DataColumnType | undefined,
    readonly start: number,
    readonly end: number,
  ) {}

  /** Takes the cell of `row`, as it is after its text was read. */
  note(value: unknown, row: number): void {
    if (typeof value !== "string" || this.type === undefined) return;

    if (this.rows.length === 0) this.example = value;
    this.rows.push(row);
  }
}

/** Rows as bits: a million of them take 128 KB, however many are in it. */
class RowSet {
  private words = new Uint32Array(0);

  add(row: number): void {
    const word = row >>> 5;
    if (word >= this.words.length) {
      const grown = new Uint32Array(Math.max(word + 1, this.words.length * 2));
      grown.set(this.words);
      this.words = grown;
    }
    this.words[word]! |= 1 << (row & 31);
  }

  remove(start: number, end: number): void {
    const last = Math.min(end, this.words.length * 32);
    for (let row = start; row < last; row++) this.words[row >>> 5]! &= ~(1 << (row & 31));
  }

  /** How many rows there are, and the first `most` of them. */
  read(most: number): { count: number; first: number[] } {
    let count = 0;
    const first: number[] = [];
    this.words.forEach((word, index) => {
      for (let bits = word; bits !== 0; bits &= bits - 1) {
        if (count < most) first.push(index * 32 + 31 - Math.clz32(bits & -bits));
        count++;
      }
    });
    return { count, first };
  }
}

interface UnreadColumn {
  readonly rows: RowSet;
  type: DataColumnType;
  /** The text of `exampleRow`, one of the rows; none once that row loaded again. */
  example?: string;
  exampleRow?: number;
}

function column_problem(sheet: Sheet, col: number, column: UnreadColumn): Problem {
  const { count, first } = column.rows.read(PLACES);
  const places = first.map((row) => `${referenceSheetName(sheet.name)}!${cellA1(row, col)}`);
  const { type, example } = column;
  const short =
    example !== undefined && example.length > EXAMPLE_LENGTH
      ? `${example.slice(0, EXAMPLE_LENGTH)}…`
      : example;
  const what =
    short === undefined
      ? "some cells hold other text, which stays text."
      : `${JSON.stringify(short)} isn't one and stays text.`;
  return {
    code: "not-converted",
    severity: "warning",
    at: places[0]!,
    ...(count > 1 ? { count, places } : {}),
    message: `Column ${colToA1(col)} holds ${COLUMN_HOLDS[type]}, but ${what}`,
    hint: HINTS[type],
  };
}

function limit_problem(filled: number, max: number): Problem {
  return {
    code: "above-cell-limit",
    severity: "warning",
    message: `The workbook has ${filled.toLocaleString("en-US")} filled cells, more than the limit of ${max.toLocaleString("en-US")} for edits.`,
    hint: "It works as usual, but an edit that adds cells is refused until enough others are cleared.",
  };
}

/** Tells a developer about a problem that no one listens for. */
export function warnDataProblem({ at, count, message, hint }: Problem): void {
  const others = count === undefined ? "" : ` (${count} cells)`;
  const place = at === undefined ? "" : `${at}${others}: `;
  console.warn(`Sheetwrite: ${place}${message} ${hint}`);
}

/**
 * Keeps the problems that the loads of a store found, and tells of each new
 * one. A problem is told nowhere else, so none can be told and not be kept.
 */
export class LoadProblems {
  /** By sheet and column key. */
  private readonly unread = new Map<SheetId, Map<string, UnreadColumn>>();
  /** The most filled cells for edits, if the workbook opened with more. */
  private passed_limit: number | undefined;

  constructor(readonly tell: (problem: Problem) => void = warnDataProblem) {}

  /** A load of some rows of a column replaces what was known about these rows only. */
  columnLoaded(sheet: Sheet, col: number, unread: UnreadTexts): void {
    const column = sheet.columns[col];
    const columns = this.unread.get(sheet.id) ?? new Map<string, UnreadColumn>();
    const known = column && columns.get(column.key);
    if (!column || (!known && unread.rows.length === 0)) return;

    const found: UnreadColumn = known ?? { rows: new RowSet(), type: unread.type! };
    found.type = unread.type ?? found.type;
    found.rows.remove(unread.start, unread.end);
    for (const row of unread.rows) found.rows.add(row);

    const example_row = found.exampleRow ?? unread.start;
    if (example_row >= unread.start && example_row < unread.end) {
      found.exampleRow = unread.rows[0];
      found.example = unread.rows.length > 0 ? unread.example : undefined;
    }

    this.unread.set(sheet.id, columns);
    if (found.rows.read(0).count > 0) columns.set(column.key, found);
    else columns.delete(column.key);
    if (!known) this.tell(column_problem(sheet, col, found));
  }

  /** The workbook opened with more filled cells than its users' edits may reach. */
  openedAboveLimit(filled: number, max: number): void {
    this.passed_limit = max;
    this.tell(limit_problem(filled, max));
  }

  /** The problems that are left; `count_filled` counts the filled cells, which takes time. */
  list(sheets: readonly Sheet[], count_filled: () => number): Problem[] {
    const problems = sheets.flatMap((sheet) => {
      const columns = this.unread.get(sheet.id);
      return sheet.columns.flatMap(({ key }, col) => {
        const column = columns?.get(key);
        return column ? column_problem(sheet, col, column) : [];
      });
    });
    if (this.passed_limit !== undefined) {
      const filled = count_filled();
      if (filled > this.passed_limit) problems.push(limit_problem(filled, this.passed_limit));
    }
    return problems;
  }
}
