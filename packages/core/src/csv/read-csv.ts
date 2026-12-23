import type { CsvImport, CsvSheet } from "@sheetwrite/wasm";

import { colToA1 } from "../a1.js";
import { DEFAULT_COL_WIDTH } from "../blank-lines.js";
import {
  engineFailedError,
  engineGeneration,
  getEngine,
  holdEngine,
  loadEngineFamilies,
  requestEngineFamilies,
} from "../engine.js";
import { unknownLimit } from "../limit-names.js";
import { numberLocale } from "../number-locales.js";
import { PageTurns } from "../page-turns.js";
import { sheetNameOfFile, validateSheetName } from "../sheet-name.js";
import { SheetwriteStore, type SheetwriteStoreOptions } from "../store.js";
import { storeEngine } from "../store/engine-registry.js";
import type {
  CsvColumn,
  CsvColumnType,
  CsvLimits,
  CsvPreview,
  CsvPreviewOptions,
  CsvProgress,
  CsvReadOptions,
  CsvReadReport,
  CsvSource,
} from "../types/csv.js";
import type { Problem } from "../types/problem.js";
import { importFailure, invalidOption } from "./csv-errors.js";
import {
  choiceNumber,
  COLUMN_REQUESTS,
  DELIMITER_SOURCES,
  delimiterCode,
  ENCODING_SOURCES,
  ENCODINGS,
  NumberReader,
  type Occurrences,
} from "./csv-numbers.js";
import {
  columnProblem,
  guessProblems,
  namesCells,
  readProblems,
  rowsLeftOut,
} from "./csv-problems.js";
import { csvBytes } from "./csv-source.js";

/** Options of {@link openCsv}. */
export interface CsvOpenOptions extends CsvReadOptions {
  /** The sheet's name; by default the file's name without its ending, or `Sheet1`. */
  sheetName?: string;

  /** Called while the file is read, at most once per pause. */
  onProgress?: (progress: CsvProgress) => void;

  /** Options of the new store. */
  storeOptions?: SheetwriteStoreOptions;
}

/** A file opened as a new workbook; see {@link openCsv}. */
export interface OpenedCsv {
  /** A new store with one sheet; call `dispose()` on it when you are done. */
  readonly workbook: SheetwriteStore;

  /** How the file was read. */
  readonly readReport: CsvReadReport;

  /** What the file had that may surprise; empty for a clean file. */
  readonly problems: readonly Problem[];
}

const DEFAULT_LIMITS: CsvLimits = {
  maxRows: 1_048_576,
  maxColumns: 16_384,
  maxCells: 20_000_000,
  maxFieldUtf8Bytes: 1024 * 1024,
};

const LIMIT_MAX = 0xffff_ffff;
const PREVIEW_ROWS = 100;
const SHEET_ID = "sheet-1";

const FIELD_CONVERSIONS = ["keepIdentifiers", "likeExcel", "textOnly"] as const;
const QUOTED_FIELD_CONVERSIONS = ["keepText", "infer"] as const;
const ROWS_PAST_LIMIT = ["fail", "leaveOut"] as const;
const DATE_ORDERS: Readonly<Record<string, number>> = { m: 0, d: 1, y: 2 };

/** The engine's numbers for a column's type. */
const COLUMN_TYPES: readonly (CsvColumnType | undefined)[] = [
  undefined,
  "text",
  "number",
  "date",
  "boolean",
];

function resolve_limits(given: Partial<CsvLimits> = {}): CsvLimits {
  const limits = { ...DEFAULT_LIMITS };
  const unknown = unknownLimit(given, Object.keys(limits));
  if (unknown !== undefined) {
    throw invalidOption("csv-import", `limits.${unknown.name}`, `does not exist. ${unknown.hint}`);
  }
  for (const name of Object.keys(limits) as (keyof CsvLimits)[]) {
    const value = given[name];
    if (value === undefined) continue;
    if (!Number.isInteger(value) || value < 1 || value > LIMIT_MAX) {
      throw invalidOption("csv-import", `limits.${name}`, "must be a whole number from 1");
    }

    limits[name] = value;
  }

  return limits;
}

function create_import(
  source: CsvSource,
  options: CsvReadOptions,
  limits: CsvLimits,
  first_rows: number,
): CsvImport {
  const choice = <Choice extends string>(
    option: string,
    value: Choice,
    choices: readonly Choice[],
  ): number => choiceNumber("csv-import", option, value, choices);
  // A string reaches the engine as UTF-8.
  const encoding = typeof source === "string" ? "utf-8" : options.encoding;
  const { delimiter, fieldConversion: field_conversion = "keepIdentifiers" } = options;
  const quoted =
    options.quotedFieldConversion ?? (field_conversion === "likeExcel" ? "infer" : undefined);
  const locale = numberLocale(options.locale);
  return new (getEngine().CsvImport)(
    // 0 leaves a choice to the engine.
    delimiter === undefined ? 0 : delimiterCode("csv-import", delimiter),
    encoding === undefined ? 0 : choice("encoding", encoding, ENCODINGS) + 1,
    choice("fieldConversion", field_conversion, FIELD_CONVERSIONS),
    quoted === undefined
      ? 0
      : choice("quotedFieldConversion", quoted, QUOTED_FIELD_CONVERSIONS) + 1,
    locale.decimal + locale.group + locale.dateSeparator,
    DATE_ORDERS[locale.shortDate[0] ?? "m"] ?? 0,
    locale.shortDate,
    Uint8Array.from(options.columnRules ?? [], (rule) =>
      choice("columnRules", rule, COLUMN_REQUESTS),
    ),
    first_rows,
    Uint32Array.of(limits.maxRows, limits.maxColumns, limits.maxFieldUtf8Bytes, limits.maxCells),
    choice("rowsPastLimit", options.rowsPastLimit ?? "fail", ROWS_PAST_LIMIT) === 1,
  );
}

interface ReadFile {
  readonly sheet: CsvSheet;
  readonly isWholeFile: boolean;
}

/**
 * Reads `source`, to its end or until `first_rows` rows when given. `use` owns
 * the sheet it gets and must free it or give it to a store.
 */
async function with_file<T>(
  source: CsvSource,
  options: CsvReadOptions & Pick<CsvOpenOptions, "onProgress">,
  first_rows: number | undefined,
  use: (file: ReadFile) => T,
): Promise<T> {
  const { signal } = options;
  signal?.throwIfAborted();
  const limits = resolve_limits(options.limits);
  await loadEngineFamilies(["csv"]);

  const generation = engineGeneration();
  // The cells lie in the engine's memory until a store takes them.
  const release = holdEngine();
  let unfinished: CsvImport | undefined;
  try {
    const file = create_import(source, options, limits, first_rows ?? 0);
    unfinished = file;
    const { pieces, totalBytes: total_bytes } = csvBytes(source, signal);
    const turns = new PageTurns();
    let bytes = 0;
    let is_whole = true;
    for await (const piece of pieces) {
      signal?.throwIfAborted();
      // A failure elsewhere stopped the engine during a pause.
      if (engineGeneration() !== generation) throw engineFailedError();
      file.push(piece);
      bytes += piece.byteLength;
      const has_enough = first_rows !== undefined && file.rowsRead() >= first_rows;
      if (has_enough || file.hasLeftOutRows()) {
        is_whole = false;
        break;
      }

      if (turns.isOver) {
        options.onProgress?.({
          rowCount: file.rowsRead(),
          byteCount: bytes,
          totalByteCount: total_bytes,
        });

        await turns.pause();
      }
    }

    signal?.throwIfAborted();
    // Both take `file`, also when they fail.
    unfinished = undefined;
    return use({ sheet: is_whole ? file.finish() : file.stop(), isWholeFile: is_whole });
  } catch (error) {
    throw importFailure(error, limits, generation);
  } finally {
    release();
    if (engineGeneration() === generation) unfinished?.free();
  }
}

function sheet_name(source: CsvSource): string {
  const is_named = typeof source === "object" && source !== null && "name" in source;
  return (
    (is_named && typeof source.name === "string" ? sheetNameOfFile(source.name) : undefined) ??
    "Sheet1"
  );
}

interface FoundFile {
  readonly report: CsvReadReport;
  readonly problems: Problem[];
}

function describe(sheet: CsvSheet, options: CsvReadOptions, name: string): FoundFile {
  const [delimiter = 0, delimiter_from = 0, encoding = 0, encoding_from = 0] = sheet.found();

  const formats = sheet.formats();
  const numbers = new NumberReader(sheet.columns());
  const columns: CsvColumn[] = [];
  const others: Occurrences[] = [];
  const skipped: boolean[] = [];
  let kept = 0;
  while (!numbers.isAtEnd) {
    const is_skipped = numbers.next() === 1;
    const type = COLUMN_TYPES[numbers.next()];
    const format = formats[numbers.next()];
    const found = numbers.occurrences();

    columns.push({
      ...(is_skipped ? {} : { sheetColumnLetters: colToA1(kept) }),
      ...(type === undefined ? {} : { typeBelowFirstRow: type }),
      ...(format ? { numberFormat: format } : {}),
      otherTypeCellCount: found.count,
    });

    others.push(found);
    skipped.push(is_skipped);
    if (!is_skipped) kept += 1;
  }

  const report: CsvReadReport = {
    delimiter: delimiter === 0 ? "," : String.fromCharCode(delimiter),
    delimiterFrom: DELIMITER_SOURCES[delimiter_from] ?? "none",
    encoding: ENCODINGS[encoding] ?? "utf-8",
    encodingFrom: ENCODING_SOURCES[encoding_from] ?? "content",
    columns,
  };

  const name_cell = namesCells(name, skipped);
  const problem_numbers = new NumberReader(sheet.problems());
  const found: Occurrences[] = [];
  while (!problem_numbers.isAtEnd) found.push(problem_numbers.occurrences());
  const [rows = 0] = sheet.size();
  const is_given = (index: number): boolean => {
    const rule = options.columnRules?.[index];
    return rule !== undefined && rule !== "auto";
  };

  return {
    report,
    problems: [
      ...guessProblems(report),
      ...(sheet.hasLeftOutRows() ? [rowsLeftOut(rows, name_cell)] : []),
      ...readProblems(found, name_cell),
      ...columns.flatMap((column, index) =>
        columnProblem(column, others[index]!, is_given(index), name_cell),
      ),
    ],
  };
}

/** The fields of the first rows, at most `most` of them. */
function first_rows(sheet: CsvSheet, most: number): string[][] {
  const texts = sheet.firstTexts();
  let start = 0;
  const rows = Array.from(sheet.firstRowLengths(), (length) => {
    const row = texts.slice(start, start + length);
    start += length;
    return row;
  });

  return rows.slice(0, most);
}

/**
 * Reads the start of a CSV or TSV file and says how it would be opened: the
 * delimiter, the encoding, each column's type and the first rows. It imports
 * nothing. Call `initSheetwrite()` first.
 *
 * @example
 * ```ts
 * import { initSheetwrite, previewCsv } from "@sheetwrite/core";
 *
 * await initSheetwrite();
 * const preview = await previewCsv("id;price\n00123;1,5\n", { locale: "de-DE" });
 * console.log(preview.delimiter, preview.columns.map((column) => column.typeBelowFirstRow));
 * ```
 * @param source - The file, its bytes, a stream or its text. A stream is
 *   canceled after the rows it needs, so open a new one for the import.
 * @see openCsv
 */
export async function previewCsv(
  source: CsvSource,
  options: CsvPreviewOptions = {},
): Promise<CsvPreview> {
  const most = options.maxPreviewRows ?? PREVIEW_ROWS;
  if (!Number.isInteger(most) || most < 1) {
    throw invalidOption("csv-import", "maxPreviewRows", "must be a whole number from 1");
  }

  return with_file(source, options, most, (file) => {
    const { sheet, isWholeFile: is_whole_file } = file;
    try {
      const { report, problems } = describe(sheet, options, sheet_name(source));
      return {
        ...report,
        rawRows: first_rows(sheet, most),
        readWholeFile: is_whole_file,
        problems,
      };
    } finally {
      sheet.free();
    }
  });
}

function create_store(sheet: CsvSheet, name: string, options: CsvOpenOptions): SheetwriteStore {
  const [rows = 0, columns = 0] = sheet.size();
  return new SheetwriteStore(
    {
      activeSheet: SHEET_ID,
      sheets: [
        {
          id: SHEET_ID,
          name,
          // A sheet has at least one cell.
          rowCount: Math.max(1, rows),
          columns: Array.from({ length: Math.max(1, columns) }, (_, index) => ({
            key: colToA1(index),
            header: colToA1(index),
            width: DEFAULT_COL_WIDTH,
            type: "general",
            ...(options.locale === undefined ? {} : { numberLocale: options.locale }),
          })),
        },
      ],
    },
    undefined,
    options.storeOptions,
  );
}

/**
 * Opens a CSV or TSV file as a new workbook with one sheet. The delimiter,
 * the encoding and the types are found from the file unless an option gives
 * them, and `problems` lists everything that was guessed or did not fit. The
 * page stays usable while a large file loads. Call `initSheetwrite()` first.
 *
 * @example
 * ```ts
 * import { createGrid, initSheetwrite, openCsv } from "@sheetwrite/core";
 *
 * async function show(file: File, container: HTMLElement) {
 *   await initSheetwrite();
 *   const { workbook, problems } = await openCsv(file);
 *   for (const problem of problems) console.warn(problem.at, problem.message);
 *   return createGrid(container, { workbook });
 * }
 * ```
 * @param source - The file, its bytes, a stream or its text.
 * @throws {@link SheetwriteError} with the code `resource-limit` when the
 *   file passes one of `limits`.
 * @see previewCsv
 * @see exportCsv
 */
export async function openCsv(source: CsvSource, options: CsvOpenOptions = {}): Promise<OpenedCsv> {
  const name = options.sheetName ?? sheet_name(source);
  if (!validateSheetName(name).ok) {
    throw invalidOption("csv-import", "sheetName", "must be a name that Excel allows for a sheet");
  }

  return with_file(source, options, undefined, ({ sheet }) => {
    const { report, problems } = describe(sheet, options, name);
    let workbook: SheetwriteStore;
    try {
      workbook = create_store(sheet, name, options);
    } catch (error) {
      sheet.free();
      throw error;
    }

    storeEngine(workbook)!.loadCsv(SHEET_ID, sheet);
    // Formulas of the file may call functions of engine modules not loaded yet.
    requestEngineFamilies();
    return { workbook, readReport: report, problems };
  });
}
