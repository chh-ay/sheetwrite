import type { Range, SheetId } from "./coordinates.js";
import type { Problem } from "./problem.js";

/** A CSV or TSV file, or its text: a string is read as it is, bytes in their encoding. */
export type CsvSource = string | Blob | ArrayBuffer | Uint8Array | ReadableStream<Uint8Array>;

/** How a file stores its characters. Windows-1252 is what older Windows programs write. */
export type CsvEncoding = "utf-8" | "utf-16le" | "utf-16be" | "windows-1252";

/** The type a column of a file has. Dates include times; percentages and amounts are numbers. */
export type CsvColumnType = "text" | "number" | "date" | "boolean";

/** The most a file may hold; a larger one fails with the code `resource-limit`. */
export interface CsvLimits {
  /** Rows; 1,048,576 by default, as in Excel. */
  maxRows: number;

  /** Columns; 16,384 by default, as in Excel. */
  maxColumns: number;

  /** Rows times columns; 20,000,000 by default. */
  maxCells: number;

  /** Bytes of one field as UTF-8, whatever the file's encoding; 1 MiB by default. */
  maxFieldUtf8Bytes: number;
}

/** How far a read or a write is. */
export interface CsvProgress {
  /** Rows read or written so far. */
  readonly rowCount: number;

  /** Bytes read or written so far. */
  readonly byteCount: number;

  /** The file's size when it is known; a stream's is not. */
  readonly totalByteCount?: number;
}

/** How {@link previewCsv} and {@link openCsv} read a file. Everything left out is found from the file. */
export interface CsvReadOptions {
  /** The character between fields: `","`, `";"`, `"\t"`, `"|"` or another ASCII character. */
  delimiter?: string;

  /** The encoding; a byte order mark in the file wins over it. */
  encoding?: CsvEncoding;

  /**
   * Which fields become numbers, dates and booleans. `"keepIdentifiers"`, the
   * default, converts numbers, dates with a year, times, percentages, amounts,
   * `TRUE` and `FALSE`, and keeps as text what may be an identifier (`00123`,
   * 16 digits, `2E3`, `MARCH1`) and formulas. `"likeExcel"` reads every field
   * as Excel does when it opens the file, formulas included. `"textOnly"`
   * keeps every field as text.
   */
  fieldConversion?: "keepIdentifiers" | "likeExcel" | "textOnly";

  /**
   * What to do with each column, by position: give it a type, leave it to
   * `fieldConversion` (`"auto"`) or leave it out (`"skip"`). A field that does
   * not fit its type stays text and is reported.
   */
  columnRules?: readonly (CsvColumnType | "auto" | "skip")[];

  /** BCP 47 locale of the numbers and dates, such as `"de-DE"`; `"en-US"` by default. */
  locale?: string;

  /**
   * What quotes around a field mean. By default `"00123"` is text, because
   * its characters need no quotes, and `"1,234.50"` is a number; a file that
   * quotes every value converts as if it had none. `"keepText"` keeps every
   * quoted field as text, which reads a file of {@link exportCsv} exactly.
   * `"infer"` ignores quotes, as Excel does; `fieldConversion: "likeExcel"`
   * implies it.
   */
  quotedFieldConversion?: "keepText" | "infer";

  /** Limits that replace the defaults. */
  limits?: Partial<CsvLimits>;

  /**
   * What happens to a file with more rows than `limits.maxRows`: `"fail"`, the
   * default, rejects with the code `resource-limit`. `"leaveOut"` keeps the
   * first rows, reads no further and reports a problem `rows-left-out`.
   */
  rowsPastLimit?: "fail" | "leaveOut";

  /** Stops the read; the promise rejects with the signal's reason. */
  signal?: AbortSignal;
}

/** Options of {@link previewCsv}. */
export interface CsvPreviewOptions extends CsvReadOptions {
  /** The most rows to return; 100 by default. */
  maxPreviewRows?: number;
}

/** What a column of a file became. */
export interface CsvColumn {
  /** Its column in the sheet, such as `B`; absent when it was left out. */
  readonly sheetColumnLetters?: string;

  /** The type given in `columnRules`, or the most common one below the first row; absent for a column of blanks. */
  readonly typeBelowFirstRow?: CsvColumnType;

  /** The number format of its first number or date, when that is not General. */
  readonly numberFormat?: string;

  /** Cells below the first row that hold something else than `typeBelowFirstRow`. */
  readonly otherTypeCellCount: number;
}

/** How a file was read. */
export interface CsvReadReport {
  /** The character between fields. */
  readonly delimiter: string;

  /**
   * How `delimiter` was found: `given`, named by a `sep=` line, `rows-agree`
   * when only it splits every sampled row alike, `guessed`, or `none` when
   * nothing splits the rows.
   */
  readonly delimiterFrom: "given" | "sep-line" | "rows-agree" | "guessed" | "none";

  /** The file's encoding. */
  readonly encoding: CsvEncoding;

  /** How `encoding` was found: `given`, by a byte order mark, by the file's content, or `guessed`. */
  readonly encodingFrom: "given" | "byte-order-mark" | "content" | "guessed";

  /** The columns, in the file's order. */
  readonly columns: readonly CsvColumn[];
}

/** The start of a file and how it would be read; see {@link previewCsv}. */
export interface CsvPreview extends CsvReadReport {
  /** The fields of the first rows, as written in the file. */
  readonly rawRows: readonly (readonly string[])[];

  /** Whether the preview read the whole file; otherwise types and problems are those of its start. */
  readonly readWholeFile: boolean;

  /** What is worth knowing before an import. */
  readonly problems: readonly Problem[];
}

/** What {@link exportCsv} writes and how. */
export interface CsvExportOptions {
  /** The sheet; the active one by default. A `range` in `scope` names its own. */
  sheet?: SheetId;

  /**
   * Which cells to write. `"displayedCells"`, the default, leaves out hidden
   * and filtered rows and columns and keeps the sort. `"allUsedCells"` writes
   * every row and column in use, in the sheet's own order. A `range` is
   * written whole, hidden cells too, in the sheet's own order.
   */
  scope?: "displayedCells" | "allUsedCells" | { range: Range };

  /**
   * What fields hold. `"values"`, the default, keeps every digit and writes
   * dates as `2024-01-02`, so the file reads back as the same values.
   * `"displayText"` writes the text the cells show, as Excel does.
   * `"formulaText"` writes formulas where cells have them, and values elsewhere.
   */
  content?: "values" | "displayText" | "formulaText";

  /** The character between fields; `","` by default, `"\t"` for TSV. */
  delimiter?: string;

  /** `"crlf"`, the default, or `"lf"`. */
  lineEnd?: "crlf" | "lf";

  /** `"utf-8"` by default. */
  encoding?: CsvEncoding;

  /** Whether the file starts with a byte order mark, which Excel needs for UTF-8; `true` by default. */
  byteOrderMark?: boolean;

  /** Texts to write as the first row. */
  headerRow?: readonly string[];

  /**
   * Puts `'` before text that starts with `=`, `+`, `-`, `@`, a tab or a
   * carriage return, which a spreadsheet may run as a formula when it opens
   * the file. The file then no longer holds the exact text. `false` by default;
   * set it when the file holds text typed by people you don't trust and will be
   * opened in a spreadsheet app.
   */
  prefixFormulaLikeText?: boolean;

  /** Stops the export; the stream fails with the signal's reason. */
  signal?: AbortSignal;

  /** Called while the file is written, once per chunk. */
  onProgress?: (progress: CsvProgress) => void;
}

/** What an export wrote. */
export interface CsvExportReport {
  /** Rows written, without the header row. */
  readonly dataRowCount: number;

  /** Columns written. */
  readonly columnCount: number;

  /** Rows and columns in use that the file lacks, because the view hides or filters them. */
  readonly omittedByView: { readonly rowCount: number; readonly columnCount: number };

  /** Cells whose text starts like a formula, and characters the encoding lacks. */
  readonly problems: readonly Problem[];
}

/** A CSV file that is written while it is read. Read it once: as a stream or as text. */
export interface CsvExport {
  /** The file's bytes, produced as they are read; cancelling it stops the export. */
  readonly stream: ReadableStream<Uint8Array>;

  /** Reads `stream` to its end and gives the file as text, without a byte order mark. */
  readAllText(): Promise<string>;

  /** What was written; settles only when the file is read to its end. */
  readonly reportAfterRead: Promise<CsvExportReport>;
}
