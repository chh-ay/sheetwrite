// Cells that the host passes in, as columnar data or pages of a data source.
// The host says which columns' texts are numbers or dates, and the engine reads
// them all at once.

import { cellA1, colToA1 } from "./a1.js";
import { CellTexts } from "./cell-texts.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { ENTRY_BOOLEAN, ENTRY_NUMBER, readColumnTexts } from "./number-texts.js";
import { referenceSheetName } from "./sheet-reference.js";
import type { CellScalar, CellValue } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { DataColumnType, DataColumnTypes } from "./types/data.js";
import type { Sheet } from "./types/document.js";
import type { Problem } from "./types/problem.js";

/** A value of host data; a `{ kind: "literal" }` one is unwrapped. */
export type HostValue = CellScalar | Exclude<CellValue, { kind: "literal" }> | undefined;

const HOLDS: Readonly<Record<DataColumnType, string>> = {
  number: "numbers",
  date: "dates",
};

const HINTS: Readonly<Record<DataColumnType, string>> = {
  number:
    "Pass numbers, or text such as 1234.5 or $1,234.50; or leave the column out of `columnTypes`.",
  date: "Pass text such as 2026-01-15 or 2026-01-15T09:30:00, or a date serial; or leave the column out of `columnTypes`.",
};

/** What the host says about the texts of the column `key`. Refuses a word that isn't a type. */
export function hostColumnType(
  types: DataColumnTypes | undefined,
  key: string,
): DataColumnType | undefined {
  if (types === undefined || !Object.hasOwn(types, key)) return undefined;

  const type = types[key];
  if (type === undefined || Object.hasOwn(HOLDS, type)) return type;

  throw new SheetwriteError(
    "invalid-argument",
    "store",
    errorMessage(
      "data-column-type",
      `The column "${key}" has the type "${type}" in columnTypes. Use "number" or "date", or leave the column out to keep its texts`,
    ),
    { context: { column: key } },
  );
}

/** Most places that a {@link Problem} names. */
const PLACES = 10;
const EXAMPLE_LENGTH = 40;

const MINUS = 0x2d;
const ZERO = 0x30;
const NINE = 0x39;

/**
 * The number of a text such as `-1234.50` or `1e-7`, which JavaScript reads to
 * the same bit as the engine, so it needn't get there. NaN for any other text.
 */
export function plainNumber(text: string): number {
  const first = text.charCodeAt(0);
  if (first !== MINUS && !(first >= ZERO && first <= NINE)) return Number.NaN;

  const number = Number(text);
  // `0x10` is a number in JavaScript only.
  const is_other_base = first === ZERO && /^0[a-z]/i.test(text);
  return Number.isFinite(number) && !is_other_base ? number + 0 : Number.NaN;
}

/** What a text is without its column's help: blank, a boolean or itself. */
function untyped_value(text: string): CellScalar {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  if (trimmed.length === 4 && trimmed.toUpperCase() === "TRUE") return true;
  if (trimmed.length === 5 && trimmed.toUpperCase() === "FALSE") return false;
  return text;
}

/** What one column's texts are, which the engine reads all at once. */
export class HostTexts {
  private readonly places: number[] = [];
  private readonly texts: string[] = [];
  /** The texts as given, of those that something surrounds. */
  private readonly originals = new Map<number, string>();

  constructor(private readonly type: DataColumnType | undefined) {}

  /** Takes the text of the cell at `place`, and gives its value when it needs no reading. */
  add(place: number, text: string): CellScalar | undefined {
    if (this.type === undefined) return untyped_value(text);

    const number = plainNumber(text);
    if (!Number.isNaN(number)) return number;

    // The engine leaves out spaces only, not a tab or a line break.
    const trimmed = text.trim();
    if (trimmed === "") return null;
    if (trimmed.length !== text.length) {
      const inner = plainNumber(trimmed);
      if (!Number.isNaN(inner)) return inner;

      this.originals.set(place, text);
    }

    this.places.push(place);
    this.texts.push(trimmed);
    return undefined;
  }

  /**
   * Gives `write` the value of each text that {@link add} kept, in that order.
   * One that doesn't fit the column stays text as given, also one that starts
   * with `=`: host data runs nothing.
   */
  read(write: (place: number, value: CellScalar) => void): void {
    const { places, texts, originals } = this;
    if (texts.length === 0) return;

    const read = readColumnTexts(CellTexts.from(texts), this.type === "date");
    for (let index = 0; index < places.length; index++) {
      const kind = read[2 * index];
      const number = read[2 * index + 1]!;
      const place = places[index]!;
      if (kind === ENTRY_NUMBER) write(place, number);
      else if (kind === ENTRY_BOOLEAN) write(place, number === 1);
      else write(place, originals.get(place) ?? texts[index]!);
    }
  }
}

/** Replaces the texts among `values`, the cells of one column of `type`, by what they are. */
export function readHostTexts(values: HostValue[], type: DataColumnType | undefined): void {
  const texts = new HostTexts(type);
  for (let place = 0; place < values.length; place++) {
    const value = values[place];
    if (typeof value === "string") values[place] = texts.add(place, value);
  }

  texts.read((place, value) => {
    values[place] = value;
  });
}

/** The texts of one column that don't fit its type, in the rows of one load from `start` to `end`. */
export class UnreadTexts {
  private count = 0;
  private example = "";
  private readonly rows: number[] = [];

  constructor(
    private readonly type: DataColumnType | undefined,
    readonly start: number,
    readonly end: number,
  ) {}

  /** Counts `value`, the cell of `row` after {@link readHostTexts}, if it is such a text. */
  note(value: HostValue, row: number): void {
    if (typeof value !== "string" || this.type === undefined) return;

    if (this.count === 0) this.example = value;
    if (this.count < PLACES) this.rows.push(row);
    this.count += 1;
  }

  get isEmpty(): boolean {
    return this.count === 0;
  }

  /** Adds what `later`, a load of later rows, found in the same column. */
  with(later: UnreadTexts): UnreadTexts {
    const both = new UnreadTexts(this.type, this.start, later.end);
    both.count = this.count + later.count;
    both.example = this.example;
    both.rows.push(...[...this.rows, ...later.rows].slice(0, PLACES));
    return both;
  }

  /** What to tell the host about column `col` of the sheet named `sheet`. */
  problem(sheet: string, col: number): Problem | undefined {
    if (this.count === 0 || this.type === undefined) return undefined;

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

/** What the loads of a store found in its columns, by sheet and column key. */
export class UnreadColumns {
  private readonly sheets = new Map<SheetId, Map<string, UnreadTexts[]>>();

  /**
   * Takes what a load found in a column, in place of what earlier loads found
   * in the same rows. Returns the column's problem if it had none before.
   */
  loaded(sheet: Sheet, col: number, unread: UnreadTexts): Problem | undefined {
    const column = sheet.columns[col];
    if (column === undefined) return undefined;

    const columns = this.sheets.get(sheet.id);
    const before = columns?.get(column.key) ?? [];
    if (before.length === 0 && unread.isEmpty) return undefined;

    const others = before.filter(({ start, end }) => end <= unread.start || start >= unread.end);
    const found = unread.isEmpty ? others : [...others, unread];
    if (columns) columns.set(column.key, found);
    else this.sheets.set(sheet.id, new Map([[column.key, found]]));
    return before.length === 0 ? unread.problem(sheet.name, col) : undefined;
  }

  /** At most one problem for each column of `sheets`. */
  problems(sheets: readonly Sheet[]): Problem[] {
    return sheets.flatMap((sheet) => {
      const columns = this.sheets.get(sheet.id);
      if (columns === undefined) return [];
      return sheet.columns.flatMap(({ key }, col) => {
        const found = (columns.get(key) ?? []).toSorted((a, b) => a.start - b.start);
        if (found.length === 0) return [];
        return found.reduce((all, next) => all.with(next)).problem(sheet.name, col) ?? [];
      });
    });
  }
}

/**
 * Tells the console, and then a grid's listeners: the store may load in the
 * grid's constructor, before a host can listen.
 */
export function announceDataProblem(
  problem: Problem,
  listeners: ReadonlySet<(problem: Problem) => void>,
  lifetime: { readonly closed: boolean },
): void {
  warnDataProblem(problem);
  tell_listeners_later(problem, listeners, lifetime);
}

/** The workbooks opened with more filled cells than their users' edits may reach. */
const OPENED_ABOVE_LIMIT = new WeakMap<object, { problem: Problem; max: number }>();

/** Tells the app that `store` opened such a workbook, now or when a grid shows it. */
export function reportOpenedAboveLimit(
  store: object,
  filled: number,
  max: number,
  tell: (problem: Problem) => void = warnDataProblem,
): void {
  const problem: Problem = {
    code: "above-cell-limit",
    severity: "warning",
    message: `The workbook has ${filled.toLocaleString("en-US")} filled cells, more than the limit of ${max.toLocaleString("en-US")} for edits.`,
    hint: "It works as usual, but an edit that adds cells is refused until enough others are cleared.",
  };
  OPENED_ABOVE_LIMIT.set(store, { problem, max });
  tell(problem);
}

/** Tells a new grid's listeners what {@link reportOpenedAboveLimit} told about its store. */
export function tellOpenedAboveLimit(
  store: object,
  listeners: ReadonlySet<(problem: Problem) => void>,
  lifetime: { readonly closed: boolean },
): void {
  const problem = OPENED_ABOVE_LIMIT.get(store)?.problem;
  if (problem) tell_listeners_later(problem, listeners, lifetime);
}

/** That problem, as long as `store` still has more cells; `filled` counts them, which takes time. */
export function openedAboveLimit(store: object, filled: () => number): Problem[] {
  const opened = OPENED_ABOVE_LIMIT.get(store);
  return opened && filled() > opened.max ? [opened.problem] : [];
}

/**
 * Tells the grid's listeners a microtask later: the controller of the framework
 * components adds its own right after the grid's constructor.
 */
function tell_listeners_later(
  problem: Problem,
  listeners: ReadonlySet<(problem: Problem) => void>,
  lifetime: { readonly closed: boolean },
): void {
  queueMicrotask(() => {
    if (lifetime.closed) return;
    for (const listener of listeners) listener(problem);
  });
}

/** Tells a developer about a problem that no one listens for. */
export function warnDataProblem({ at, count, message, hint }: Problem): void {
  const others = count === undefined ? "" : ` (${count} cells)`;
  const place = at === undefined ? "" : `${at}${others}: `;
  console.warn(`Sheetwrite: ${place}${message} ${hint}`);
}
