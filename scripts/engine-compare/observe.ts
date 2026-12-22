import { decodePackedWindow } from "../../packages/core/src/store/window-reader.js";
import {
  ERROR_SENTINELS,
  KIND_BOOL,
  KIND_ERROR,
  KIND_FORMULA,
  KIND_NUMBER,
  KIND_STRING,
  NO_STRING,
  PERSISTED_SOURCE_FORMULA,
  PERSISTED_SOURCE_REFERENCE,
} from "../../packages/core/src/store/wire-tags.js";
import type { CellStore } from "../../packages/wasm/loader.js";
import type { CellInput, Facts, Rect } from "./types.js";

const SPILL_FIELDS = 4;
const CHANGED_FIELDS = 5;
const TEXT_SHOWN = 200;
/** A sheet is read as one window up to this many cells, and past it cell by cell. */
const WINDOW_CELL_LIMIT = 400_000;
/** Cells read one by one from a sheet whose used area is larger than a window. */
const SPARSE_CELL_LIMIT = 20_000;
/** Rows read of a spill or pivot on such a sheet, besides its last cell. */
const SPILL_ROWS_LIMIT = 1_000;
/** The rules of one word in a window's conditional matches. */
const MASK_BITS = 32;
const UTF8_DECODER = new TextDecoder();

export interface SavedCell {
  row: number;
  col: number;
  input: CellInput;
  style: number;
}

/** A sheet as the readers need it: its label in addresses, and the build's handle. */
export interface ReadableSheet {
  index: number;
  handle: number;
}

export function columnName(col: number): string {
  let name = "";
  for (let left = col + 1; left > 0; left = Math.floor((left - 1) / 26)) {
    name = String.fromCharCode(65 + ((left - 1) % 26)) + name;
  }

  return name;
}

export function cellName(row: number, col: number): string {
  return `${columnName(col)}${row + 1}`;
}

/** The row and column of `B3`, both from 0. */
export function cellAddress(cell: string): [row: number, col: number] {
  const [, letters = "", digits = "1"] = /^([A-Z]+)(\d+)$/.exec(cell) ?? [];
  let col = 0;
  for (const letter of letters) col = col * 26 + letter.charCodeAt(0) - 64;
  return [Number(digits) - 1, col - 1];
}

function rect_name(top: number, left: number, bottom: number, right: number): string {
  const start = cellName(top, left);
  return top === bottom && left === right ? start : `${start}:${cellName(bottom, right)}`;
}

/** The shortest text that reads back as the same binary64, so equal texts mean equal bits. */
export function numberFact(value: number): string {
  return Object.is(value, -0) ? "-0" : String(value);
}

export function textFact(text: string): string {
  if (text.length <= TEXT_SHOWN) return JSON.stringify(text);
  return `${JSON.stringify(text.slice(0, TEXT_SHOWN))}… (${text.length} characters, ${Bun.hash(text).toString(16)})`;
}

function error_fact(slot: number): string {
  return ERROR_SENTINELS[slot] ?? `error ${slot}`;
}

/** One cell as a reader gives it: its kind, number and text; undefined for an empty cell. */
export function cellFact(
  kind: number,
  number: number,
  text: string | undefined,
): string | undefined {
  if (kind === KIND_ERROR) return text ?? error_fact(number);
  if (kind === KIND_STRING) return textFact(text ?? "");
  if (kind === KIND_BOOL) return number === 0 ? "FALSE" : "TRUE";
  if (kind === KIND_NUMBER || kind === KIND_FORMULA) return numberFact(number);
  return undefined;
}

/**
 * The values of rows `top..bottom` and columns `0..cols` by address. A window
 * read tells the error `#N/A` from the text `"#N/A"`; the batched read does not.
 */
export function readWindow(
  store: CellStore,
  sheet: ReadableSheet,
  { row: top, col: left, rows, cols }: Rect,
  values: Facts,
  formats: Facts,
): void {
  const view = store.getWindow(
    sheet.handle,
    top,
    top + rows,
    Uint32Array.from({ length: cols }, (_, offset) => left + offset),
  );

  const window = decodePackedWindow(view.takePacked());
  const local = window.localStringCount === 0 ? [] : view.takeStrings();
  view.free();
  const ids = [...new Set(window.stringIds)].filter((id) => id !== NO_STRING);
  const pooled = ids.length === 0 ? [] : store.poolStrings(Uint32Array.from(ids));
  const texts = new Map(ids.map((id, index) => [id, pooled[index] ?? ""]));
  const label_at = (offset: number) => {
    const row = top + Math.floor(offset / window.nCols);
    return `${sheet.index}!${cellName(row, left + (offset % window.nCols))}`;
  };

  const words = Math.ceil(window.condActive.length / MASK_BITS);
  for (let offset = 0; offset < window.kinds.length; offset++) {
    const holds = [...window.condActive].filter((_, bit) => {
      const word = window.condMatches[offset * words + Math.floor(bit / MASK_BITS)] ?? 0;
      return ((word >>> (bit % MASK_BITS)) & 1) === 1;
    });

    if (holds.length > 0) {
      formats[label_at(offset)] = `rules ${holds.join(" ")}`;
    }

    const kind = window.kinds[offset] ?? 0;
    if (kind === 0) continue;
    const pool_id = window.stringIds[offset] ?? NO_STRING;
    const local_index = window.stringIndex[offset] ?? -1;
    // An error result comes as text that is not in the pool.
    const fact =
      pool_id === NO_STRING && local_index >= 0
        ? local[local_index]
        : cellFact(kind, window.numbers[offset] ?? 0, texts.get(pool_id));
    if (fact === undefined) continue;
    values[label_at(offset)] = fact;
  }
}

/** The values of `cells` from the batched read. */
export function readCells(
  store: CellStore,
  sheet: ReadableSheet,
  cells: readonly (readonly [row: number, col: number])[],
  values: Facts,
): void {
  const rows = Uint32Array.from(cells, ([row]) => row);
  const cols = Uint32Array.from(cells, ([, col]) => col);
  const snapshot = store.cellSnapshots(sheet.handle, rows, cols);
  if (snapshot === undefined) throw new Error("cellSnapshots refused its coordinates");
  const { kinds, numbers, strings, textIndex: text_index } = snapshot;
  snapshot.free();

  for (const [index, [row, col]] of cells.entries()) {
    const text = strings[text_index[index] ?? -1];
    const fact = cellFact(kinds[index] ?? 0, numbers[index] ?? 0, text);
    if (fact !== undefined) values[`${sheet.index}!${cellName(row, col)}`] = fact;
  }
}

/** The sheet's saved cells; `sheetIndex` turns the handle in a reference into a sheet's position. */
export function readSaved(
  store: CellStore,
  handle: number,
  sheetIndex: (handle: number) => number,
): SavedCell[] {
  const packed = store.persistedCellData(handle);
  const cells: SavedCell[] = [];
  const texts: [cell: SavedCell, id: number][] = [];
  let at = 0;

  while (at < packed.length) {
    const [row = 0, col = 0, kind = 0, number = 0, style = 0, text = -1, source = 0, length = 0] =
      packed.subarray(at, at + 8);
    at += 8;
    const cell: SavedCell = { row, col, input: null, style };
    cells.push(cell);

    if (source === PERSISTED_SOURCE_FORMULA) {
      const words = Math.ceil(length / 4);
      const bytes = Uint32Array.from(packed.subarray(at, at + words));
      at += words;
      cell.input = { f: UTF8_DECODER.decode(new Uint8Array(bytes.buffer, 0, length)) };
    } else if (source === PERSISTED_SOURCE_REFERENCE) {
      cell.input = {
        r: [sheetIndex(packed[at] ?? 0), packed[at + 1] ?? 0, packed[at + 2] ?? 0],
      };

      at += length;
    } else if (kind === KIND_STRING) texts.push([cell, text]);
    else if (kind === KIND_ERROR) cell.input = { e: number };
    else if (kind === KIND_BOOL) cell.input = number !== 0;
    else if (kind === KIND_NUMBER) cell.input = Object.is(number, -0) ? { n: "-0" } : number;
  }

  const strings = store.poolStrings(Uint32Array.from(texts, ([, id]) => id));
  for (const [index, [cell]] of texts.entries()) cell.input = strings[index] ?? "";
  return cells;
}

/** A saved cell's content on its own, without its style. */
export function inputFact(input: CellInput): string {
  if (input === null) return "";
  if (typeof input === "string") return textFact(input);
  if (typeof input === "number") return numberFact(input);
  if (typeof input === "boolean") return input ? "TRUE" : "FALSE";
  if ("f" in input) return input.f;
  if ("e" in input) return error_fact(input.e);
  if ("n" in input) return input.n;
  const [sheet, row, col] = input.r;
  return `ref ${sheet}!${cellName(row, col)}`;
}

export function readRanges(ranges: Uint32Array, sheet: ReadableSheet, facts: Facts): Rect[] {
  const rects: Rect[] = [];
  for (let at = 0; at < ranges.length; at += SPILL_FIELDS) {
    const [row = 0, col = 0, bottom = 0, right = 0] = ranges.subarray(at, at + SPILL_FIELDS);
    facts[`${sheet.index}!${cellName(row, col)}`] = rect_name(row, col, bottom, right);
    rects.push({ row, col, rows: bottom - row + 1, cols: right - col + 1 });
  }

  return rects;
}

/**
 * Every value the sheet shows and the conditional-format rules that hold for
 * each cell, read as one window when its used area allows; reading cell by
 * cell gives no rules. Returns false when a sheet was too large to read whole.
 */
export function readValues(
  store: CellStore,
  sheet: ReadableSheet,
  saved: readonly SavedCell[],
  filled: readonly Rect[],
  window: boolean,
  values: Facts,
  formats: Facts,
): boolean {
  const rows = store.rowCount(sheet.handle);
  const cols = store.colCount(sheet.handle);
  let bottom = 0;
  let right = 0;

  for (const { row, col } of saved) {
    bottom = Math.max(bottom, row + 1);
    right = Math.max(right, col + 1);
  }

  for (const rect of filled) {
    bottom = Math.max(bottom, rect.row + rect.rows);
    right = Math.max(right, rect.col + rect.cols);
  }

  // A margin past the used area shows a value left where no cell should be.
  bottom = Math.min(rows, bottom + 4);
  right = Math.min(cols, right + 2);
  if (bottom === 0 || right === 0) return true;

  if (window && bottom * right <= WINDOW_CELL_LIMIT) {
    readWindow(store, sheet, { row: 0, col: 0, rows: bottom, cols: right }, values, formats);
    return true;
  }

  const cells = new Map<string, [number, number]>();
  let whole = filled.every(({ rows: count }) => count <= SPILL_ROWS_LIMIT);
  const add = (row: number, col: number) => {
    if (row >= rows || col >= cols) return;
    if (cells.size < SPARSE_CELL_LIMIT) cells.set(`${row},${col}`, [row, col]);
    else whole = false;
  };

  for (const { row, col } of saved) add(row, col);
  for (const rect of filled) {
    add(rect.row + rect.rows - 1, rect.col + rect.cols - 1);
    for (let row = rect.row; row < rect.row + Math.min(rect.rows, SPILL_ROWS_LIMIT); row++) {
      for (let col = rect.col; col < rect.col + rect.cols; col++) add(row, col);
    }
  }

  readCells(store, sheet, [...cells.values()], values);
  return whole;
}

/** Half-open rectangles `[top, bottom, left, right]`. */
type Span = readonly [top: number, bottom: number, left: number, right: number];

/**
 * The cells of `spans` as rectangles that no longer depend on how the engine
 * cut or ordered them: maximal row bands, each with its merged column runs.
 */
function canonical_spans(spans: readonly Span[]): Span[] {
  const edges = [...new Set(spans.flatMap(([top, bottom]) => [top, bottom]))].sort((a, b) => a - b);
  const bands: { top: number; bottom: number; runs: [number, number][] }[] = [];

  for (let index = 0; index + 1 < edges.length; index++) {
    const top = edges[index] ?? 0;
    const bottom = edges[index + 1] ?? 0;
    const runs: [number, number][] = [];
    const across = spans
      .filter((span) => span[0] <= top && span[1] >= bottom && span[2] < span[3])
      .sort((a, b) => a[2] - b[2]);
    for (const [, , left, right] of across) {
      const last = runs.at(-1);
      if (last && left <= last[1]) last[1] = Math.max(last[1], right);
      else runs.push([left, right]);
    }

    if (runs.length === 0) continue;
    const above = bands.at(-1);
    if (above?.bottom === top && String(above.runs) === String(runs)) above.bottom = bottom;
    else bands.push({ top, bottom, runs });
  }

  return bands.flatMap(({ top, bottom, runs }) =>
    runs.map(([left, right]): Span => [top, bottom, left, right]),
  );
}

/** The cells one commit reports as changed. */
export class ChangeReport {
  private readonly spans = new Map<number, Span[]>();

  constructor(
    readonly overflowed: boolean,
    packed: Uint32Array,
    sheet_index: (handle: number) => number,
  ) {
    for (let at = 0; at < packed.length; at += CHANGED_FIELDS) {
      const [handle = 0, top = 0, bottom = 0, left = 0, right = 0] = packed.subarray(
        at,
        at + CHANGED_FIELDS,
      );

      const sheet = sheet_index(handle);
      const spans = this.spans.get(sheet) ?? [];
      spans.push([top, bottom, left, right]);
      this.spans.set(sheet, spans);
    }
  }

  covers(sheet: number, row: number, col: number): boolean {
    if (this.overflowed) return true;
    return (this.spans.get(sheet) ?? []).some(
      ([top, bottom, left, right]) => row >= top && row < bottom && col >= left && col < right,
    );
  }

  facts(): Facts {
    if (this.overflowed) return { report: "everything" };
    const facts: Facts = {};

    for (const [sheet, spans] of this.spans) {
      facts[String(sheet)] = canonical_spans(spans)
        .map(([top, bottom, left, right]) => rect_name(top, left, bottom - 1, right - 1))
        .join(" ");
    }

    return facts;
  }
}
