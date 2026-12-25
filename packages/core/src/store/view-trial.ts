// TRIAL for move 10, never merged: one window through the engine's `viewTrial`.
import type { ViewMemory } from "@sheetwrite/wasm";

import { getEngine } from "../engine.js";
import { isGeneralCode } from "../number-format-kind.js";
import type { CellScalar, Column } from "../types/cell.js";
import type { StyleList } from "./style-list.js";
import { KIND_BOOL, KIND_EMPTY, KIND_NUMBER } from "./wire-tags.js";

const HEADER_WORDS = 8;
const ERROR_COLOR = 255;
const GENERAL = 0x80;
const decoder = new TextDecoder();

export interface TrialFlags {
  on: boolean;
  /** Milliseconds spent on reading windows and getting number texts, and how many reads. */
  spent: number;
  reads: number;
  /** Ask only for rows that the last answer of the same version doesn't hold. */
  newRowsOnly?: boolean;
  /** Rises with every edit. */
  version?: number;
  /** The panes of the frame that is about to be read, which one call brings. */
  panes?: readonly TrialPane[];
}

export interface TrialPane {
  readonly rows: { readonly start: number; readonly end: number };
  readonly columns: readonly number[];
}

export const trial: TrialFlags = ((globalThis as { viewTrial?: TrialFlags }).viewTrial ??= {
  on: false,
  spent: 0,
  reads: 0,
});

export interface TrialNumbers {
  readonly texts: (string | undefined)[];
  readonly colors: Uint8Array;
  /** The numbers that show as General, which may need less room. */
  readonly general: readonly number[];
}

export class TrialReader {
  #waiting: { pane: TrialPane; seen: SeenPane }[] = [];
  #kept: KeptPane[] = [];

  /** `pane`, read with all other panes of its frame when the grid named them. */
  read(pane: TrialPane, call: (parts: Uint32Array) => Uint8Array): SeenPane {
    const panes = trial.panes ?? [pane];
    if (trial.panes !== undefined || this.#waiting.length === 0) {
      trial.panes = undefined;
      const answers = trial.newRowsOnly
        ? this.#read_new_rows(panes, call)
        : read_whole(panes, call);
      this.#waiting = panes.map((each, slot) => ({ pane: each, seen: answers[slot]! }));
    }
    const next = this.#waiting.shift()!;
    if (next.pane.rows.start !== pane.rows.start || next.pane.columns.length !== pane.columns.length) {
      throw new Error("trial: another pane than named");
    }
    return next.seen;
  }

  #read_new_rows(panes: readonly TrialPane[], call: (parts: Uint32Array) => Uint8Array): SeenPane[] {
    const version = trial.version ?? 0;
    const missing = panes.map((pane, slot) => missing_rows(pane, this.#kept[slot], version));
    const asked = panes.flatMap(({ columns }, slot) =>
      missing[slot]!.end > missing[slot]!.start ? [{ rows: missing[slot]!, columns }] : [],
    );
    const fresh = asked.length === 0 ? [] : read_whole(asked, call);
    let used = 0;
    const answers = panes.map((pane, slot) => {
      const rows = missing[slot]!;
      const added = rows.end > rows.start ? fresh[used++] : undefined;
      if (added !== undefined && rows.start === pane.rows.start && rows.end === pane.rows.end) return added;
      return joined(this.#kept[slot]!, added, rows, pane.rows);
    });
    // Rules that reach the new rows only make the masks differ: read it all again.
    const whole = answers.some((answer) => answer === undefined) ? read_whole(panes, call) : (answers as SeenPane[]);
    this.#kept = panes.map((pane, slot) => ({ version, pane, seen: whole[slot]! }));
    // The painter's styles are written into the places; the kept ones stay as read.
    return whole.map((seen) => ({ ...seen, styleIds: seen.styleIds.slice() }));
  }

  #memory: ViewMemory | undefined;
  #styles = -1;
  #columns: readonly Column[] | undefined;

  /** The memory, with the formats of every style and column. */
  memory(list: StyleList, columns: readonly Column[]): ViewMemory {
    const memory = (this.#memory ??= new (getEngine().ViewMemory)());
    const of_columns = this.#columns === columns ? undefined : columns.map((c) => list.ofColumn(c));
    if (of_columns === undefined && this.#styles === list.size) return memory;

    const numbers = of_columns ?? columns.map((column) => list.ofColumn(column));
    const codes: string[] = [];
    const code_of = (number: number): number => {
      const code = list.painted(Uint32Array.of(number))[0]?.numberFormat;
      if (code === undefined || isGeneralCode(code)) return 0;
      const known = codes.indexOf(code);
      return known >= 0 ? known + 1 : codes.push(code);
    };
    const tags = [...new Set(columns.map((column) => column.numberLocale ?? "en-US"))];
    const style_codes = Uint32Array.from({ length: list.size }, (_, number) => code_of(number));
    const column_codes = Uint32Array.from(numbers, code_of);
    const column_tags = Uint32Array.from(
      columns,
      (column) => tags.indexOf(column.numberLocale ?? "en-US") + 1,
    );
    if (!memory.setFormats([], tags, codes, style_codes, column_codes, column_tags)) {
      throw new Error("trial: unknown language");
    }
    this.#styles = list.size;
    this.#columns = columns;
    return memory;
  }
}

type SeenPane = ReturnType<typeof decodeView>;

interface KeptPane {
  readonly version: number;
  readonly pane: TrialPane;
  readonly seen: SeenPane;
}

function read_whole(panes: readonly TrialPane[], call: (parts: Uint32Array) => Uint8Array): SeenPane[] {
  const packed = call(Uint32Array.from(panes.flatMap(part_of)));
  let start = 0;
  return panes.map(() => {
    const seen = decodeView(packed, start);
    start += seen.byteLength;
    return seen;
  });
}

/** The rows of `pane` that `kept` doesn't hold, in one piece, or all of them. */
function missing_rows({ rows, columns }: TrialPane, kept: KeptPane | undefined, version: number) {
  if (kept === undefined || kept.version !== version || kept.seen.localIds !== undefined) return rows;
  const { pane, seen } = kept;
  const same_columns =
    pane.columns === columns ||
    (pane.columns.length === columns.length && pane.columns.every((col, i) => col === columns[i]));
  const had = { start: pane.rows.start, end: pane.rows.start + seen.nRows };
  if (!same_columns || had.end !== pane.rows.end) return rows;
  if (had.start <= rows.start && rows.start < had.end) {
    return { start: Math.min(had.end, rows.end), end: rows.end };
  }
  if (had.start < rows.end && rows.end <= had.end) return { start: rows.start, end: had.start };
  return rows;
}

const same = (a: ArrayLike<number>, b: ArrayLike<number>): boolean => {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
};

/** The rows of `rows` out of both answers; nothing when their rules differ. */
function joined(
  { pane, seen: old }: KeptPane,
  added: SeenPane | undefined,
  added_rows: { start: number; end: number },
  rows: { start: number; end: number },
): SeenPane | undefined {
  if (added !== undefined) {
    if (added.localIds !== undefined || added.nRows !== added_rows.end - added_rows.start) return undefined;
    if (!same(added.condActive, old.condActive)) return undefined;
    if (!same(added.conditionalValues, old.conditionalValues)) return undefined;
  }
  const cols = old.nCols;
  const count = (rows.end - rows.start) * cols;
  const words = Math.ceil(old.condActive.length / 32);
  const styles = Array.from(old.styleDict);
  const into = {
    kinds: new Uint8Array(count),
    colors: new Uint8Array(count),
    numbers: new Float64Array(count),
    values: new Array<CellScalar>(count),
    texts: new Array<string | undefined>(count),
    general: [] as number[],
    styleIds: new Uint32Array(count),
    condMatches: new Uint32Array(count * words),
  };
  const copy = (from: SeenPane, first: number, start: number, end: number): void => {
    const begin = (start - first) * cols;
    const stop = (end - first) * cols;
    const shift = (start - rows.start) * cols - begin;
    into.kinds.set(from.kinds.subarray(begin, stop), begin + shift);
    into.colors.set(from.shown.colors.subarray(begin, stop), begin + shift);
    into.numbers.set(from.numbers.subarray(begin, stop), begin + shift);
    into.condMatches.set(from.condMatches.subarray(begin * words, stop * words), (begin + shift) * words);
    const places = Array.from(from.styleDict, (style) => {
      const known = styles.indexOf(style);
      return known >= 0 ? known : styles.push(style) - 1;
    });
    const moved = places.some((place, i) => place !== i);
    if (!moved) into.styleIds.set(from.styleIds.subarray(begin, stop), begin + shift);
    for (let i = begin; i < stop; i++) {
      into.values[i + shift] = from.values[i]!;
      into.texts[i + shift] = from.shown.texts[i];
      if (moved) into.styleIds[i + shift] = places[from.styleIds[i]!]!;
    }
    for (const cell of from.shown.general) {
      if (cell >= begin && cell < stop) into.general.push(cell + shift);
    }
  };
  copy(old, pane.rows.start, Math.max(rows.start, pane.rows.start), Math.min(rows.end, pane.rows.end));
  if (added !== undefined) copy(added, added_rows.start, added_rows.start, added_rows.end);
  return {
    ...old,
    nRows: rows.end - rows.start,
    kinds: into.kinds,
    numbers: into.numbers,
    values: into.values,
    shown: { texts: into.texts, colors: into.colors, general: into.general },
    styleIds: into.styleIds,
    styleDict: Uint32Array.from(styles),
    condMatches: into.condMatches,
    byteLength: added?.byteLength ?? 0,
  };
}

const part_of = ({ rows, columns }: TrialPane): number[] => [
  rows.start,
  rows.end,
  columns.length,
  ...columns,
];

export function decodeView(all: Uint8Array, at: number) {
  const packed = all.subarray(at);
  const base = packed.byteOffset;
  const header = new Uint32Array(packed.buffer, base, HEADER_WORDS);
  const [rows = 0, columns = 0, style_count = 0, section = 0, text_bytes = 0, value_count = 0] =
    header;
  const errors = header[7] ?? 0;
  const count = rows * columns;
  const numbers_start = Math.ceil((HEADER_WORDS * 4 + 2 * count) / 8) * 8;
  const values_start = numbers_start + 8 * count;
  const ends_start = values_start + 8 * value_count;
  const styles_start = ends_start + 4 * count;
  const dict_start = styles_start + 4 * count;
  const section_start = dict_start + 4 * style_count;
  const texts_start = section_start + 4 * section;

  const kinds = packed.subarray(HEADER_WORDS * 4, HEADER_WORDS * 4 + count);
  const colors = packed.subarray(HEADER_WORDS * 4 + count, HEADER_WORDS * 4 + 2 * count);
  const numbers = new Float64Array(packed.buffer, base + numbers_start, count);
  const ends = new Uint32Array(packed.buffer, base + ends_start, count);
  const rules = new Uint32Array(packed.buffer, base + section_start, section);
  const active = rules[0] ?? 0;
  const joined = decoder.decode(packed.subarray(texts_start, texts_start + text_bytes));

  const values = new Array<CellScalar>(count);
  const texts = new Array<string | undefined>(count);
  const local_strings: string[] = [];
  const general: number[] = [];
  const local_ids = errors > 0 ? new Int32Array(count).fill(-1) : undefined;
  let start = 0;
  for (let i = 0; i < count; i++) {
    const kind = kinds[i];
    const end = ends[i]!;
    if (kind === KIND_EMPTY) values[i] = null;
    else if (kind === KIND_NUMBER) {
      values[i] = numbers[i]!;
      if (end > start) texts[i] = joined.slice(start, end);
      if (colors[i] === GENERAL) {
        colors[i] = 0;
        general.push(i);
      }
    } else if (kind === KIND_BOOL) values[i] = numbers[i] !== 0;
    else {
      const text = joined.slice(start, end);
      values[i] = text;
      if (colors[i] === ERROR_COLOR) {
        colors[i] = 0;
        local_ids![i] = local_strings.push(text) - 1;
      }
    }
    start = end;
  }

  return {
    nRows: rows,
    nCols: columns,
    kinds,
    numbers,
    values,
    shown: { texts, colors, general } satisfies TrialNumbers,
    localIds: local_ids,
    localStrings: local_strings,
    conditionalValues: new Float64Array(packed.buffer, base + values_start, value_count),
    styleIds: new Uint32Array(packed.buffer, base + styles_start, count),
    styleDict: new Uint32Array(packed.buffer, base + dict_start, style_count),
    condActive: rules.subarray(1, 1 + active),
    condMatches: rules.subarray(1 + active),
    byteLength: header[6] ?? 0,
  };
}
