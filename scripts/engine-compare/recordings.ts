import { readdir } from "node:fs/promises";
import { basename, join } from "node:path";

import { parseFormula } from "./formula-tree.js";
import { calledFunctions } from "./formulas.js";
import { cellAddress, cellName, numberFact, textFact } from "./observe.js";
import type { CellInput, Rect, Step } from "./types.js";

/** Formulas entered in one case, so that one crash costs few of them. */
const FORMULAS_PER_CASE = 100;
const SPARE_CELLS = 45;
/** What Excel puts below the last column of a table: a sum of numbers, a count of anything else. */
const SUM_SHOWN = 109;
const COUNT_SHOWN = 103;
/** The cells a sheet of the engine can hold in memory. */
const SHEET_CELLS = 20_000_000;
const CELL_RANGE = /^\$?[A-Z]{1,3}\$?\d+(?::\$?[A-Z]{1,3}\$?\d+)?$/i;

type RecordedValue =
  | { n: string; bits: string }
  | { t: string }
  | { b: boolean }
  | { e: string }
  | null;
type RecordedInput = number | boolean | string | null | Record<string, string>;
type RecordedStep = { op: string; sheet?: string } & Record<string, unknown>;

interface RecordedAnswer {
  formula: string | Record<string, string>;
  value?: RecordedValue;
  values?: RecordedValue[][];
  spill?: string;
  refused?: string;
  hung?: unknown;
  failed?: unknown;
  /** The cell wasn't there when the file was opened. */
  missing?: boolean;
}

interface RecordedReading {
  step: number;
  refused?: string;
  watched?: { range: string; sheet: string; values?: RecordedValue[][] }[];
}

interface RecordedGroup {
  id: string;
  sheet?: string;
  grid?: RecordedInput[][];
  cells?: Record<string, RecordedInput>;
  sheets?: Record<string, Record<string, RecordedInput>>;
  names?: Record<string, string>;
  tables?: { name: string; range: string; sheet?: string; header?: boolean; totals?: boolean }[];
  formats?: Record<string, string>;
  hiddenRows?: string[];
  file?: string;
  at: string;
  results: RecordedAnswer[];
  steps?: RecordedStep[];
  after: RecordedReading[];
}

/** One recorded formula, or one watched range after one step, and where a case shows it. */
export interface RecordedRow {
  id: string;
  /** The outermost function, or the kind of edit. */
  subject: string;
  /** What was entered or done. */
  text: string;
  step: number;
  sheet: number;
  row: number;
  col: number;
  /** Excel's values as facts; null for a blank cell. */
  values: (string | null)[][];
  /** The spilled range, or undefined where Excel's result is one cell or a range was read. */
  spill: string | undefined;
  /** Whether the engine's spill must be Excel's; false for a range read after an edit. */
  comparesSpill: boolean;
  refused: boolean;
}

export interface RecordedCase {
  setup: Step[];
  /** Each row's own steps; rows of formulas stand alone, those of edits build on each other. */
  steps: Step[];
  rows: RecordedRow[];
  independent: boolean;
}

/** A hash of everything entered before each row is read, so a score is only reused for the same input. */
export function inputHashes(cases: readonly RecordedCase[]): Map<string, string> {
  const hashes = new Map<string, string>();

  for (const { setup, steps, rows, independent } of cases) {
    const base = Bun.hash(JSON.stringify(setup));
    const upto: bigint[] = [];
    let last = base;

    for (const step of steps) {
      last = BigInt(Bun.hash(JSON.stringify(step), independent ? base : last));
      upto.push(last);
    }

    for (const { id, step } of rows) hashes.set(id, (upto[step] ?? base).toString(36));
  }

  return hashes;
}

export interface Recordings {
  cases: RecordedCase[];
  /** Recorded rows that this tool cannot set up in the engine, by reason. */
  skipped: Record<string, number>;
}

class NotReproduced extends Error {}

function value_fact(value: RecordedValue): string | null {
  if (value === null) return null;
  if ("t" in value) return textFact(value.t);
  if ("b" in value) return value.b ? "TRUE" : "FALSE";
  if ("e" in value) return value.e;
  return numberFact(new Float64Array(BigInt64Array.of(BigInt(value.bits)).buffer)[0] ?? Number.NaN);
}

function cell_input(input: RecordedInput): CellInput {
  if (typeof input === "string") return input.startsWith("=") ? { f: input } : input;
  if (typeof input !== "object" || input === null) return input;
  if (input.text !== undefined) return input.text;
  throw new NotReproduced(`a cell entered as ${Object.keys(input)[0]}`);
}

function rect_of(range: string): Rect {
  const [first = "", last = first] = range.replaceAll("$", "").split(":");
  const [top, left] = cellAddress(first);
  const [bottom, right] = cellAddress(last);

  // Excel takes the corners in any order.
  return {
    row: Math.min(top, bottom),
    col: Math.min(left, right),
    rows: Math.abs(bottom - top) + 1,
    cols: Math.abs(right - left) + 1,
  };
}

/** `2:3` or `B:C` as a position and a count. */
function lines_of(range: string): { at: number; count: number } {
  const [first = "", last = first] = range.split(":");
  const line = (text: string) =>
    /^\d+$/.test(text) ? Number(text) - 1 : cellAddress(`${text}1`)[1];
  return { at: line(first), count: line(last) - line(first) + 1 };
}

/** The sheets and steps of one recorded group. */
class GroupSteps {
  readonly steps: Step[] = [];
  readonly heights: number[] = [];
  private readonly sheets: string[] = [];
  private readonly edited: { rows: number; cols: number };
  private tables = 0;

  constructor(private readonly group: RecordedGroup) {
    if (group.file !== undefined) throw new NotReproduced("a workbook opened from a file");
    const own = this.own_cells();
    const at = rect_of(group.at);
    let rows = at.row;
    let cols = at.col;

    for (const [row, col] of own.keys()) {
      rows = Math.max(rows, row);
      cols = Math.max(cols, col);
    }

    for (const { spill, values } of group.results) {
      const area = spill === undefined ? { ...at, rows: 1, cols: 1 } : rect_of(spill);
      rows = Math.max(rows, area.row + area.rows, at.row + (values?.length ?? 1));
      cols = Math.max(cols, area.col + area.cols, at.col + (values?.[0]?.length ?? 1));
    }

    this.edited = this.edited_size();
    this.add_sheet(group.sheet ?? "Sheet1", rows, cols);
    for (const [name, cells] of Object.entries(group.sheets ?? {})) {
      const places = Object.keys(cells).map(cellAddress);
      const bottom = Math.max(0, ...places.map(([row]) => row));
      const right = Math.max(0, ...places.map(([, col]) => col));
      this.add_sheet(name, bottom, right);
    }

    for (const [name, refers_to] of Object.entries(group.names ?? {})) {
      this.define(name, null, refers_to);
    }

    for (const [[row, col], input] of own) this.write(0, row, col, input);
    for (const [name, cells] of Object.entries(group.sheets ?? {})) {
      for (const [address, input] of Object.entries(cells)) {
        this.write(this.sheet(name), ...cellAddress(address), input);
      }
    }

    for (const table of group.tables ?? []) this.add_table(table);
    if (group.hiddenRows) this.hide(0, group.hiddenRows);
  }

  /**
   * The size every sheet needs for the edits: all cells an edit or a reading
   * names, and the rows and columns that edits delete. Edits rename and add
   * sheets, so it is one size for all.
   */
  private edited_size(): { rows: number; cols: number } {
    let [rows, cols, lost_rows, lost_cols] = [0, 0, 0, 0];
    const cover = (range: unknown, more = { rows: 0, cols: 0 }) => {
      if (typeof range !== "string" || !CELL_RANGE.test(range)) return;
      const area = rect_of(range);
      rows = Math.max(rows, area.row + area.rows + more.rows);
      cols = Math.max(cols, area.col + area.cols + more.cols);
    };

    for (const step of this.group.steps ?? []) {
      for (const address of Object.keys(step.cells ?? {})) cover(address);
      cover(step.range);
      cover(step.from);
      if (step.op === "cut") cover(step.to, rect_of(String(step.from)));
      if (step.op === "deleteRows") lost_rows += lines_of(String(step.range)).count;
      if (step.op === "deleteColumns") lost_cols += lines_of(String(step.range)).count;
    }

    for (const { watched = [] } of this.group.after ?? []) {
      for (const { range } of watched) cover(range);
    }

    return { rows: rows + lost_rows, cols: cols + lost_cols };
  }

  private own_cells(): Map<[number, number], RecordedInput> {
    const { grid = [], cells = {} } = this.group;
    return new Map([
      ...grid.flatMap((inputs, row) =>
        inputs.map((input, col): [[number, number], RecordedInput] => [[row, col], input]),
      ),
      ...Object.entries(cells).map(([address, input]): [[number, number], RecordedInput] => [
        cellAddress(address),
        input,
      ]),
    ]);
  }

  sheet(name: string | undefined): number {
    const index = name === undefined ? 0 : this.sheets.lastIndexOf(name);
    if (index < 0) throw new NotReproduced("a sheet that is not there");
    return index;
  }

  private add_sheet(name: string, rows: number, cols: number): void {
    this.sheets.push(name);
    const width = Math.max(cols, this.edited.cols) + SPARE_CELLS;
    const wanted = Math.max(rows, this.edited.rows) + SPARE_CELLS;
    const height = Math.min(wanted, Math.floor(SHEET_CELLS / width));
    if (height < this.edited.rows) {
      throw new NotReproduced("an edit on more cells than a sheet in memory can hold");
    }
    this.steps.push({ op: "sheet", name, rows: height, cols: width, storage: "dense" });
    this.heights.push(height);
  }

  private write(sheet: number, row: number, col: number, input: RecordedInput): void {
    if (input === null) return;
    const cells = [[cell_input(input)]];
    this.steps.push({ op: "write", sheet, row, col, how: "cells", cells });
  }

  /**
   * Defines a name by its formula, also for a plain range: the engine then moves
   * it with its cells, and it may reach past a sheet that is smaller than Excel's.
   */
  private define(name: string, scope: number | null, refers_to: string): void {
    this.steps.push({ op: "name", name, scope, target: { formula: refers_to } });
  }

  private add_table(table: NonNullable<RecordedGroup["tables"]>[number]): void {
    if (table.header === false) throw new NotReproduced("a table without a header");
    const sheet = this.sheet(table.sheet);
    const rect = rect_of(table.range);
    const { row, col, cols } = rect;
    const columns = Array.from({ length: cols }, (_, offset) => {
      const header = this.written(sheet, row, col + offset);
      if (typeof header !== "string") throw new NotReproduced("a table header Excel writes itself");
      return header;
    });

    const totals = table.totals === true;
    if (totals && cols === 1) throw new NotReproduced("a totals row over one column");
    const total_row = row + rect.rows;
    const last = col + cols - 1;
    if (totals) rect.rows += 1;
    this.tables += 1;
    const id = `t${this.tables}`;
    const { name } = table;
    this.steps.push({ op: "table", id, name, sheet, rect, header: true, totals, columns });
    if (!totals) return;
    const sums = typeof this.written(sheet, row + 1, last) === "number";
    const data = `${cellName(row + 1, last)}:${cellName(total_row - 1, last)}`;
    this.write(sheet, total_row, col, "Total");
    this.write(sheet, total_row, last, `=SUBTOTAL(${sums ? SUM_SHOWN : COUNT_SHOWN},${data})`);
  }

  private written(sheet: number, row: number, col: number): CellInput | undefined {
    const found = this.steps.findLast(
      (step) => step.op === "write" && step.sheet === sheet && step.row === row && step.col === col,
    );

    return found?.op === "write" ? found.cells[0]?.[0] : undefined;
  }

  private hide(sheet: number, ranges: readonly string[]): void {
    const manual = ranges.map(lines_of).flatMap(({ at, count }) => [at, at + count - 1]);
    this.steps.push({ op: "hide", sheet, manual, kept: null });
  }

  /** Adds the steps for one recorded edit. */
  edit(step: RecordedStep): void {
    const { op } = step;
    const text = (key: string) => String(step[key]);

    switch (op) {
      case "set":
        for (const [address, input] of Object.entries(
          step.cells as Record<string, RecordedInput>,
        )) {
          const [row, col] = cellAddress(address);
          const sheet = this.sheet(step.sheet);

          if (input === null) {
            const cells = [[null]];
            this.steps.push({ op: "write", sheet, row, col, how: "cells", cells });
          } else this.write(sheet, row, col, input);
        }

        return;
      case "clear":
        this.steps.push({
          op: "clear",
          sheet: this.sheet(step.sheet),
          rect: rect_of(text("range")),
          contents: true,
          style: false,
        });

        return;
      case "cut": {
        const sheet = this.sheet(step.sheet);
        const [row, col] = cellAddress(text("to"));
        this.steps.push({
          op: "moveCells",
          sheet,
          rect: rect_of(text("from")),
          toSheet: step.toSheet === undefined ? sheet : this.sheet(text("toSheet")),
          toRow: row,
          toCol: col,
          shift: false,
        });

        return;
      }
      case "insertRows":
      case "deleteRows":
      case "insertColumns":
      case "deleteColumns":
        this.steps.push({
          op: op.startsWith("insert") ? "insert" : "delete",
          axis: op.endsWith("Rows") ? "rows" : "cols",
          sheet: this.sheet(step.sheet),
          ...lines_of(text("range")),
        });

        return;
      case "renameSheet": {
        const sheet = this.sheet(text("from"));
        this.sheets[sheet] = text("to");
        this.steps.push({ op: "renameSheet", sheet, name: text("to") });
        return;
      }
      case "addSheet":
        this.add_sheet(text("name"), 0, 0);
        return;
      case "deleteSheet": {
        const sheet = this.sheet(text("name"));
        this.sheets[sheet] = "";
        this.steps.push({ op: "removeSheet", sheet });
        return;
      }
      case "addName":
      case "changeName":
      case "addSheetName":
        this.define(
          text("name"),
          op === "addSheetName" ? this.sheet(step.sheet) : null,
          text("refersTo"),
        );

        return;
      case "deleteName":
        this.steps.push({ op: "removeName", name: text("name"), scope: null });
        return;
      case "addTable":
        this.add_table({
          name: text("name"),
          range: text("range"),
          ...(step.sheet ? { sheet: step.sheet } : {}),
        });

        return;
      case "iterate":
        this.steps.push({
          op: "iterate",
          enabled: step.on === true,
          iterations: 100,
          change: 0.001,
        });

        return;
      case "hideRows":
        this.hide(this.sheet(step.sheet), [text("range")]);
        return;
      case "format":
      case "recalculate":
      case "rebuild":
        return;
      default:
        throw new NotReproduced(`the edit ${op}`);
    }
  }
}

function subject_of(formula: string): string {
  const tree = parseFormula(formula);
  return (tree && calledFunctions(tree)[0]) ?? "operators";
}

function has_answer({ hung, failed, missing, values }: RecordedAnswer): boolean {
  if (hung !== undefined || failed !== undefined || missing) return false;
  return values === undefined || values.flat().length > 0;
}

function formula_cases(
  file: string,
  group: RecordedGroup,
  skip: (why: string) => void,
): RecordedCase[] {
  const { steps: setup, heights } = new GroupSteps(group);
  const height = heights[0] ?? 0;
  const { row, col } = rect_of(group.at);
  const entered: { step: Step; row: RecordedRow }[] = [];

  for (const [index, answer] of group.results.entries()) {
    const { spill } = answer;
    const legacy = typeof answer.formula === "object" && answer.formula.legacy !== undefined;
    const formula = typeof answer.formula === "string" ? answer.formula : answer.formula.legacy;
    if (formula === undefined) skip("a formula entered with Ctrl+Shift+Enter");
    else if (spill !== undefined && row + rect_of(spill).rows > height) {
      skip("a spill longer than a sheet in memory can be");
    } else if (!has_answer(answer)) skip("no answer from Excel");
    else {
      entered.push({
        step: {
          op: "write",
          sheet: 0,
          row,
          col,
          how: "cells",
          cells: [[{ f: formula }]],
          ...(legacy ? { legacy } : {}),
        },
        row: {
          id: `${file}/${group.id}/${index + 1}`,
          subject: `${subject_of(formula)}${legacy ? " in an old file" : ""}`,
          text: formula,
          step: 0,
          sheet: 0,
          row,
          col,
          values: (answer.values ?? [[answer.value ?? null]]).map((line) => line.map(value_fact)),
          spill,
          comparesSpill: true,
          refused: answer.refused !== undefined,
        },
      });
    }
  }

  return Array.from({ length: Math.ceil(entered.length / FORMULAS_PER_CASE) }, (_, part) => {
    const some = entered.slice(part * FORMULAS_PER_CASE, (part + 1) * FORMULAS_PER_CASE);
    return {
      setup,
      steps: some.map(({ step }) => step),
      rows: some.map(({ row: recorded }, step) => ({ ...recorded, step })),
      independent: true,
    };
  });
}

function edit_case(
  file: string,
  group: RecordedGroup,
  skip: (why: string) => void,
): RecordedCase[] {
  if (!group.steps?.length) return [];
  const made = new GroupSteps(group);
  const setup = [...made.steps];
  const rows: RecordedRow[] = [];
  let reason: string | undefined;

  for (const reading of group.after) {
    const step = group.steps[reading.step];
    try {
      if (step && reason === undefined && reading.refused === undefined) made.edit(step);
      for (const { range, sheet, values } of reading.watched ?? []) {
        if (reason !== undefined || values === undefined || values.flat().length === 0) {
          skip(reason ?? "a range on a sheet that is gone");
          continue;
        }

        const { row, col } = rect_of(range);
        rows.push({
          id: `${file}/${group.id}/${reading.step + 1}/${sheet}!${range}`,
          subject: `edit: ${step?.op ?? "start"}`,
          text: `${sheet}!${range} after ${step ? JSON.stringify(step) : "the start"}`,
          step: made.steps.length - 1 - setup.length,
          sheet: made.sheet(sheet),
          row,
          col,
          values: values.map((line) => line.map(value_fact)),
          spill: undefined,
          comparesSpill: false,
          refused: false,
        });
      }
    } catch (error) {
      if (!(error instanceof NotReproduced)) throw error;
      reason = error.message;
      for (const _ of reading.watched ?? []) skip(reason);
    }
  }

  return [{ setup, steps: made.steps.slice(setup.length), rows, independent: false }];
}

/** The recordings in the JSON files of `folder`, as cases for one engine. */
export async function readRecordings(folder: string): Promise<Recordings> {
  const cases: RecordedCase[] = [];
  const skipped: Record<string, number> = {};
  const files = (await readdir(folder)).filter((name) => name.endsWith(".json")).sort();

  for (const name of files) {
    const { groups = [] } = (await Bun.file(join(folder, name)).json()) as {
      groups?: RecordedGroup[];
    };

    for (const group of groups) {
      const skip = (why: string, count = 1) => {
        skipped[why] = (skipped[why] ?? 0) + count;
      };

      try {
        const file = basename(name, ".json");
        cases.push(...formula_cases(file, group, skip), ...edit_case(file, group, skip));
      } catch (error) {
        if (!(error instanceof NotReproduced)) throw error;
        const readings = group.steps?.length
          ? group.after.reduce((sum, { watched = [] }) => sum + watched.length, 0)
          : 0;
        skip(error.message, group.results.length + readings);
      }
    }
  }

  return { cases, skipped };
}
