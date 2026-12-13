import { formulaBarText } from "./cell-input.js";
import { isGeneralCode } from "./general-format.js";
import { numberFormatDateKind } from "./number-format-kind.js";
import { formatNumberUncached } from "./number-format.js";
import { findMatcher, hasWildcards } from "./search-replace.js";
import type { CellScalar, CellStyle, Column } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { SearchOptions } from "./types/grid.js";
import type { VisibleWindowView } from "./types/store.js";

/** Which text Find compares for a number: the formula bar's, or the shown one. */
export type FindLookIn = "formulas" | "values";

/**
 * The text Find compares for a number in a number format other than General,
 * as Excel's Find does: the formula bar's text (`1/15/2026`, `15%`) when it
 * looks in formulas, the shown text (`$4.50`) when it looks in values. Null
 * for anything else, and for a number the formula bar shows as stored, which
 * the engine compares as it is.
 */
export function formattedNumberText(
  value: CellScalar | undefined,
  format: string | undefined,
  locale: string | undefined,
  look_in: FindLookIn,
): string | null {
  if (typeof value !== "number" || format === undefined || isGeneralCode(format)) return null;
  // The shared text cache keeps what the grid shows; a pass over a column would push it out.
  return look_in === "values"
    ? formatNumberUncached(value, format, locale)
    : formulaBarText(value, format, locale);
}

/** Whether a number in `format` can show a text other than the stored number, so Find reads it. */
function shows_text(format: string | undefined, look_in: FindLookIn): boolean {
  if (format === undefined || isGeneralCode(format)) return false;
  return look_in === "values" || numberFormatDateKind(format) !== null || format.endsWith("%");
}

/** What the cache reads from the store. */
export interface FormattedTextSource {
  /** The sheet's columns and row count. */
  sheet(id: SheetId): { readonly rowCount: number; readonly columns: readonly Column[] };
  /** The store's style table, whose number formats any cell may carry. */
  styleTable(): readonly CellStyle[] | undefined;
  /** Data rows `rows` of `cols`, as the grid reads them. */
  window(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
  ): VisibleWindowView;
  /**
   * The formula cells of `sheet`, by `row * width + col` for its `width`
   * columns, or null when they can't be listed at once; `isFormula` then
   * reads each cell.
   */
  formulaCells(sheet: SheetId): ReadonlySet<number> | null;
  isFormula(sheet: SheetId, row: number, col: number): boolean;
}

/**
 * Rows one block covers: a prefill step writes at least one, so a step
 * overruns its budget by at most one block (about 5 ms for a formatted
 * column on a slow machine).
 */
const BLOCK_ROWS = 2_048;
/** Separates kept texts; a needle holding it compares text by text. */
const SEPARATOR = "\u0000";
/** ASCII code units, one bit each, of the characters a set of texts can hold. */
const ALPHABET_WORDS = 4;
const ASCII_LIMIT = 128;
const WORD_SHIFT = 5;
const BIT_MASK = 31;
/** Characters any number format may print beside those in its code: digits, signs, separators. */
const NUMBER_CHARACTERS = "0123456789-+.,%/ ()e";
/** A narrowed search reads the last hits alone while they are under this share of the texts. */
const NARROW_SHARE = 4;

type Alphabet = Uint32Array;

function add_characters(alphabet: Alphabet, text: string): void {
  for (let index = 0; index < text.length; index++) {
    let code = text.charCodeAt(index);
    if (code >= ASCII_LIMIT) continue;
    // ASCII upper case to lower case.
    if (code >= 65 && code <= 90) code += 32;
    alphabet[code >> WORD_SHIFT]! |= 1 << (code & BIT_MASK);
  }
}

/** Whether `alphabet` lacks one of `codes`, lower-case ASCII code units of the query. */
function lacks_any(alphabet: Alphabet, codes: readonly number[]): boolean {
  return codes.some((code) => (alphabet[code >> WORD_SHIFT]! & (1 << (code & BIT_MASK))) === 0);
}

/** The characters a number in each locale's separators and digits can print. */
const locale_characters = new Map<string, string>();

function locale_text(locale: string | undefined): string {
  const key = locale ?? "en-US";
  let text = locale_characters.get(key);
  if (text === undefined) {
    text = new Intl.NumberFormat(key, { useGrouping: true }).format(-1_234_567.891);
    locale_characters.set(key, text);
  }
  return text;
}

/**
 * Every character a number in one of `formats` can show, or null when one of
 * them can show any (a date or time names its months, days and AM/PM).
 */
function formats_alphabet(
  formats: Iterable<string>,
  locale: string | undefined,
  look_in: FindLookIn,
): Alphabet | null {
  const alphabet = new Uint32Array(ALPHABET_WORDS);
  add_characters(alphabet, NUMBER_CHARACTERS);
  for (const format of formats) {
    if (numberFormatDateKind(format) !== null) return null;
    // The formula bar shows a percent as digits and `%`; the shown text prints
    // the code's literals, which are among its characters.
    if (look_in === "values") add_characters(alphabet, format);
  }
  add_characters(alphabet, locale_text(locale));
  return alphabet;
}

/** The lower-case ASCII code units of a plain query, or null when wildcards make some optional. */
function query_codes(query: string): number[] | null {
  if (hasWildcards(query)) return null;
  const codes: number[] = [];
  for (const character of query.toLowerCase()) {
    const code = character.charCodeAt(0);
    if (character.length === 1 && code < ASCII_LIMIT) codes.push(code);
  }
  return codes;
}

/** The last plain query a block answered, so a longer one reads only its hits. */
interface BlockHits {
  readonly options: string;
  readonly needle: string;
  readonly entries: Uint32Array;
}

/** The kept texts of one block of rows of one column. */
class TextBlock {
  /** Rows, rising, of the cells whose match their text decides. */
  readonly rows: Uint32Array;
  /** Each kept text between separators: `\0t0\0t1\0...\0`. */
  private readonly text: string;
  /** The same, each text lower-cased on its own; `text` itself when that changes none. */
  private readonly folded: string;
  /** Where each text starts in `text`, and one past the end of the last. */
  private readonly starts: Uint32Array;
  private readonly folded_starts: Uint32Array;
  /** The characters the texts hold. */
  readonly alphabet: Alphabet = new Uint32Array(ALPHABET_WORDS);
  private last: BlockHits | null = null;

  constructor(rows: readonly number[], texts: readonly string[]) {
    this.rows = Uint32Array.from(rows);
    this.text = SEPARATOR + texts.join(SEPARATOR) + SEPARATOR;
    this.starts = starts_of(texts);
    const folded = texts.map((text) => text.toLowerCase());
    const joined = SEPARATOR + folded.join(SEPARATOR) + SEPARATOR;
    const same = joined === this.text;
    this.folded = same ? this.text : joined;
    this.folded_starts = same ? this.starts : starts_of(folded);
    add_characters(this.alphabet, this.folded);
  }

  /** Indexes into `rows` of the texts `query` matches. */
  hits(query: string, opts: SearchOptions, matcher: (text: string) => boolean): Uint32Array {
    if (this.rows.length === 0) return this.rows;
    const match_case = opts.matchCase === true;
    const whole = opts.wholeCell === true;
    const hay = match_case ? this.text : this.folded;
    const starts = match_case ? this.starts : this.folded_starts;
    const needle = match_case ? query : query.toLowerCase();
    if (hasWildcards(query) || needle.includes(SEPARATOR)) {
      return this.each_text(this.text, this.starts, matcher);
    }
    if (whole) return whole_hits(hay, starts, needle);

    const options = match_case ? "case" : "fold";
    const last = this.last;
    const narrowed =
      last?.options === options &&
      needle.includes(last.needle) &&
      last.entries.length * NARROW_SHARE < this.rows.length;
    const entries = narrowed
      ? narrowed_hits(hay, starts, needle, last.entries)
      : substring_hits(hay, starts, needle);
    this.last = { options, needle, entries };
    return entries;
  }

  /** Indexes of the texts `matcher` matches, text by text. */
  private each_text(
    hay: string,
    starts: Uint32Array,
    matcher: (text: string) => boolean,
  ): Uint32Array {
    const entries: number[] = [];
    for (let entry = 0; entry < this.rows.length; entry++) {
      if (matcher(hay.slice(starts[entry], starts[entry + 1]! - 1))) entries.push(entry);
    }
    return Uint32Array.from(entries);
  }
}

/** Where each of `texts` starts once joined between separators, and one past the end of the last. */
function starts_of(texts: readonly string[]): Uint32Array {
  const starts = new Uint32Array(texts.length + 1);
  let offset = 1;
  for (const [index, text] of texts.entries()) {
    starts[index] = offset;
    offset += text.length + 1;
  }
  starts[texts.length] = offset;
  return starts;
}

/** Indexes of the texts in `hay` that hold `needle`, which holds no separator, so no match crosses two texts. */
function substring_hits(hay: string, starts: Uint32Array, needle: string): Uint32Array {
  const entries: number[] = [];
  let entry = 0;
  let at = hay.indexOf(needle, 1);
  while (at !== -1) {
    while (starts[entry + 1]! <= at) entry++;
    entries.push(entry);
    at = hay.indexOf(needle, starts[entry + 1]!);
    entry++;
  }
  return Uint32Array.from(entries);
}

/** Indexes of the texts in `hay` equal to `needle`. */
function whole_hits(hay: string, starts: Uint32Array, needle: string): Uint32Array {
  const entries: number[] = [];
  const framed = SEPARATOR + needle + SEPARATOR;
  let entry = 0;
  let at = hay.indexOf(framed);
  while (at !== -1) {
    while (starts[entry]! <= at) entry++;
    // The text starts after the separator at `at`.
    entries.push(entry);
    at = hay.indexOf(framed, at + framed.length - 1);
  }
  return Uint32Array.from(entries);
}

/** Those of `earlier`, indexes of texts that held a part of `needle`, that hold all of it. */
function narrowed_hits(
  hay: string,
  starts: Uint32Array,
  needle: string,
  earlier: Uint32Array,
): Uint32Array {
  const entries: number[] = [];
  for (const entry of earlier) {
    if (hay.slice(starts[entry], starts[entry + 1]! - 1).includes(needle)) entries.push(entry);
  }
  return Uint32Array.from(entries);
}

/** One column's blocks, from row 0 to `built`. */
interface ColumnTexts {
  readonly blocks: TextBlock[];
  built: number;
  /** Written cells that hold something other than a number its text decides: text, a formula. */
  others: number;
}

/** The kept texts of one sheet for one Look in. */
interface SheetTexts {
  readonly columns: Map<number, ColumnTexts>;
  formulas: ReadonlySet<number> | null | undefined;
}

/** The searched columns that can hold a formatted number, and the formats a cell can carry. */
interface Candidates {
  readonly columns: readonly number[];
  readonly cellFormats: readonly string[];
}

/**
 * Find's texts of numbers in a number format, kept while the find bar is
 * open. Each column's texts are written once, a block of rows at a time,
 * between frames or as a search needs them; a change drops the columns it
 * touches. A search then corrects the engine's matches, which compare
 * numbers as stored, from these texts.
 */
export class FormattedTexts {
  private readonly sheets = new Map<string, SheetTexts>();

  constructor(private readonly source: FormattedTextSource) {}

  /** Drops every kept text. */
  clear(): void {
    this.sheets.clear();
  }

  /** Drops the texts of `cols` of `sheet`, or of every column. */
  invalidate(sheet: SheetId, cols: Iterable<number> | "all"): void {
    for (const look_in of ["formulas", "values"] as const) {
      const texts = this.sheets.get(sheet_key(sheet, look_in));
      if (!texts) continue;
      if (cols === "all") {
        this.sheets.delete(sheet_key(sheet, look_in));
        continue;
      }
      for (const col of cols) texts.columns.delete(col);
    }
  }

  /** Drops every sheet's texts but `sheet`'s. */
  keepOnly(sheet: SheetId): void {
    for (const key of this.sheets.keys()) {
      if (!key.startsWith(sheet_key(sheet, ""))) this.sheets.delete(key);
    }
  }

  /**
   * The columns of `searched` whose matches the written texts decide alone:
   * every row is written, and every cell that holds anything is a number
   * Find reads by its text. The engine needn't search them.
   */
  decidedColumns(sheet: SheetId, opts: SearchOptions, searched: readonly number[]): Set<number> {
    const look_in: FindLookIn = opts.lookIn === "values" ? "values" : "formulas";
    const texts = this.sheets.get(sheet_key(sheet, look_in));
    const decided = new Set<number>();
    if (!texts) return decided;
    const row_count = this.source.sheet(sheet).rowCount;
    for (const col of this.candidates(sheet, searched, look_in).columns) {
      const column = texts.columns.get(col);
      if (column?.built === row_count && column.others === 0) decided.add(col);
    }
    return decided;
  }

  /**
   * Writes the next block of a column of `sheet` that can hold a formatted
   * number; whether every such column is written.
   */
  buildStep(sheet: SheetId, look_in: FindLookIn): boolean {
    const metadata = this.source.sheet(sheet);
    const all = metadata.columns.map((_, col) => col);
    const { columns } = this.candidates(sheet, all, look_in);
    const texts = this.sheet_texts(sheet, look_in);
    for (const col of columns) {
      const column = column_of(texts, col);
      if (column.built >= metadata.rowCount) continue;
      this.build_block(sheet, look_in, col, column);
      return false;
    }
    return true;
  }

  /**
   * The engine's matches `found`, `[row, col, ...]` row by row, corrected
   * for numbers in a number format other than General: the engine compares
   * a number as stored (`0.15`), Excel the text Find reads for it (`15%`).
   * Columns without such numbers keep the engine's matches, and the result
   * keeps their order without a sort.
   */
  correct(
    sheet: SheetId,
    query: string,
    opts: SearchOptions,
    searched: readonly number[],
    found: Uint32Array,
  ): Uint32Array {
    const look_in: FindLookIn = opts.lookIn === "values" ? "values" : "formulas";
    const metadata = this.source.sheet(sheet);
    const { columns, cellFormats: cell_formats } = this.candidates(sheet, searched, look_in);
    if (columns.length === 0 || metadata.rowCount === 0) return found;

    const texts = this.sheet_texts(sheet, look_in);
    const codes = query_codes(query);
    const matcher = findMatcher(query, opts);
    const corrections: ColumnCorrection[] = [];
    for (const col of columns) {
      const column = column_of(texts, col);
      const unbuilt =
        column.built < metadata.rowCount &&
        codes !== null &&
        this.unbuilt_lacks(metadata.columns[col], cell_formats, look_in, codes);
      if (!unbuilt) {
        while (column.built < metadata.rowCount) this.build_block(sheet, look_in, col, column);
      }
      corrections.push(column_correction(col, column, { query, opts, matcher, codes }));
    }
    const kept = corrections.filter(
      (correction) => correction.keeps || correction.built < metadata.rowCount,
    );
    if (kept.length === 0) return found;
    return merge_corrections(found, kept, (row, col) =>
      this.is_formatted_number(sheet, look_in, row, col),
    );
  }

  /** Whether no number of `column` in a format a cell can carry can show one of `codes`. */
  private unbuilt_lacks(
    column: Column | undefined,
    cell_formats: readonly string[],
    look_in: FindLookIn,
    codes: readonly number[],
  ): boolean {
    const formats = shows_text(column?.numberFormat, look_in)
      ? [column?.numberFormat ?? "", ...cell_formats]
      : cell_formats;
    const alphabet = formats_alphabet(formats, column?.numberLocale, look_in);
    return alphabet !== null && lacks_any(alphabet, codes);
  }

  /** Whether the cell at `row`, `col`, past its column's written texts, is a number Find reads by its text. */
  private is_formatted_number(
    sheet: SheetId,
    look_in: FindLookIn,
    row: number,
    col: number,
  ): boolean {
    const view = this.source.window(sheet, { start: row, end: row + 1 }, [col]);
    const column = this.source.sheet(sheet).columns[col];
    const text = formattedNumberText(
      view.values[0],
      view.styles[view.styleIds[0] ?? 0]?.numberFormat ?? column?.numberFormat,
      column?.numberLocale,
      look_in,
    );
    return text !== null && !this.excluded(sheet, look_in)(row, col);
  }

  /**
   * Whether Look in: Formulas finds the cell by its formula, as the engine
   * reads it, rather than by the text of its number.
   */
  private excluded(sheet: SheetId, look_in: FindLookIn): (row: number, col: number) => boolean {
    if (look_in !== "formulas") return () => false;
    const texts = this.sheet_texts(sheet, look_in);
    if (texts.formulas === undefined) texts.formulas = this.source.formulaCells(sheet);
    const formulas = texts.formulas;
    if (formulas === null) return (row, col) => this.source.isFormula(sheet, row, col);
    const width = this.source.sheet(sheet).columns.length;
    return (row, col) => formulas.has(row * width + col);
  }

  /** The searched columns that can hold a number Find reads by its text. */
  private candidates(sheet: SheetId, searched: readonly number[], look_in: FindLookIn): Candidates {
    const metadata = this.source.sheet(sheet);
    const styles = this.source.styleTable();
    const cell_formats: string[] = [];
    for (const style of styles ?? []) {
      const format = style.numberFormat;
      if (format !== undefined && shows_text(format, look_in)) cell_formats.push(format);
    }
    // A cell's own format can sit in any column; a column's format only in its own.
    const any_cell = styles === undefined || cell_formats.length > 0;
    const unique = [...new Set(searched)];
    const columns = any_cell
      ? unique
      : unique.filter((col) => shows_text(metadata.columns[col]?.numberFormat, look_in));
    return { columns, cellFormats: cell_formats };
  }

  private sheet_texts(sheet: SheetId, look_in: FindLookIn): SheetTexts {
    const key = sheet_key(sheet, look_in);
    let texts = this.sheets.get(key);
    if (!texts) {
      texts = { columns: new Map(), formulas: undefined };
      this.sheets.set(key, texts);
    }
    return texts;
  }

  /** Writes the texts of the next block of rows of `col`. */
  private build_block(sheet: SheetId, look_in: FindLookIn, col: number, column: ColumnTexts): void {
    const metadata = this.source.sheet(sheet);
    const start = column.built;
    const end = Math.min(metadata.rowCount, start + BLOCK_ROWS);
    const view = this.source.window(sheet, { start, end }, [col]);
    const meta = metadata.columns[col];
    const excluded = this.excluded(sheet, look_in);
    const rows: number[] = [];
    const texts: string[] = [];
    for (let index = 0; index < view.values.length; index++) {
      const value = view.values[index];
      const text = formattedNumberText(
        value,
        view.styles[view.styleIds[index] ?? 0]?.numberFormat ?? meta?.numberFormat,
        meta?.numberLocale,
        look_in,
      );
      if (text === null || excluded(start + index, col)) {
        // An empty cell matches no query.
        if (value !== null && value !== undefined && value !== "") column.others += 1;
        continue;
      }
      rows.push(start + index);
      texts.push(text);
    }
    column.blocks.push(new TextBlock(rows, texts));
    column.built = end;
  }
}

function sheet_key(sheet: SheetId, look_in: FindLookIn | ""): string {
  return `${sheet}${SEPARATOR}${look_in}`;
}

function column_of(texts: SheetTexts, col: number): ColumnTexts {
  let column = texts.columns.get(col);
  if (!column) {
    column = { blocks: [], built: 0, others: 0 };
    texts.columns.set(col, column);
  }
  return column;
}

/** How one column corrects the engine's matches. */
interface ColumnCorrection {
  readonly col: number;
  readonly column: ColumnTexts;
  /** Rows, rising, whose text matches. */
  readonly hits: readonly number[];
  /** Whether a written row holds a number its text decides. */
  readonly keeps: boolean;
  /** Rows from here on are not written: each engine match there is read on its own. */
  readonly built: number;
}

/** One search, as each block compares it. */
interface BlockQuery {
  readonly query: string;
  readonly opts: SearchOptions;
  readonly matcher: (text: string) => boolean;
  /** The plain query's lower-case ASCII code units; null with wildcards. */
  readonly codes: readonly number[] | null;
}

function column_correction(
  col: number,
  column: ColumnTexts,
  { query, opts, matcher, codes }: BlockQuery,
): ColumnCorrection {
  const hits: number[] = [];
  let keeps = false;
  for (const block of column.blocks) {
    if (block.rows.length === 0) continue;
    keeps = true;
    // A text never holds a character its block's texts lack.
    if (codes !== null && lacks_any(block.alphabet, codes)) continue;
    for (const entry of block.hits(query, opts, matcher)) hits.push(block.rows[entry]!);
  }
  return { col, column, hits, keeps, built: column.built };
}

/** Walks a column's kept rows at rising rows. */
class KeptRows {
  private block = 0;
  private position = 0;

  constructor(private readonly blocks: readonly TextBlock[]) {}

  /** Whether `row`, at or after the last row asked, is kept. */
  has(row: number): boolean {
    const blocks = this.blocks;
    for (;;) {
      const rows = blocks[this.block]?.rows;
      if (!rows) return false;
      while (this.position < rows.length && rows[this.position]! < row) this.position++;
      if (this.position < rows.length) return rows[this.position] === row;
      this.block++;
      this.position = 0;
    }
  }
}

/**
 * `found` without the kept cells of `corrections`, whose text decides, and
 * with their hits, in row-major order, merged without a sort. A match past a
 * column's written rows asks `formatted` whether its text decides.
 */
function merge_corrections(
  found: Uint32Array,
  corrections: readonly ColumnCorrection[],
  formatted: (row: number, col: number) => boolean,
): Uint32Array {
  const by_col: ({ kept: KeptRows; built: number } | undefined)[] = [];
  let hit_count = 0;
  for (const correction of corrections) {
    by_col[correction.col] = {
      kept: new KeptRows(correction.column.blocks),
      built: correction.built,
    };
    hit_count += correction.hits.length;
  }
  const hits = merged_hits(corrections, hit_count);
  const out = new Uint32Array(found.length + hits.length);
  let written = 0;
  let next_hit = 0;
  for (let offset = 0; offset < found.length; offset += 2) {
    const row = found[offset]!;
    const col = found[offset + 1]!;
    const column = by_col[col];
    if (column && (row < column.built ? column.kept.has(row) : formatted(row, col))) continue;
    while (
      next_hit < hits.length &&
      (hits[next_hit]! < row || (hits[next_hit] === row && hits[next_hit + 1]! < col))
    ) {
      out[written++] = hits[next_hit]!;
      out[written++] = hits[next_hit + 1]!;
      next_hit += 2;
    }
    out[written++] = row;
    out[written++] = col;
  }
  out.set(hits.subarray(next_hit), written);
  written += hits.length - next_hit;
  return out.subarray(0, written);
}

/** Every column's hits as `[row, col, ...]`, row by row and each row's by column. */
function merged_hits(corrections: readonly ColumnCorrection[], count: number): Uint32Array {
  const out = new Uint32Array(count * 2);
  const active = corrections
    .filter((correction) => correction.hits.length > 0)
    .sort((left, right) => left.col - right.col);
  const lists = active.map((correction) => correction.hits);
  const cols = active.map((correction) => correction.col);
  const heads = new Uint32Array(active.length);
  let written = 0;
  while (written < out.length) {
    let row = Number.POSITIVE_INFINITY;
    for (let index = 0; index < lists.length; index++) {
      const head = lists[index]![heads[index]!];
      if (head !== undefined && head < row) row = head;
    }
    for (let index = 0; index < lists.length; index++) {
      if (lists[index]![heads[index]!] !== row) continue;
      out[written++] = row;
      out[written++] = cols[index]!;
      heads[index]! += 1;
    }
  }
  return out;
}
