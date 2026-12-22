import type { CsvExport as EngineCsvExport, EngineInstance } from "@sheetwrite/wasm";

import { getEngine, loadEngineFamilies } from "../engine.js";
import { errorMessage } from "../error-text.js";
import { SheetwriteError } from "../errors.js";
import { PageTurns } from "../page-turns.js";
import { IncompleteDataError, type StoreDataEngine } from "../store/data-engine.js";
import { storeEngine } from "../store/engine-registry.js";
import { visibleColumns } from "../store/ranges.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { CsvExport, CsvExportOptions, CsvExportReport } from "../types/csv.js";
import type { Sheet } from "../types/document.js";
import type { Store } from "../types/store.js";
import { engineFailure, invalidOption } from "./csv-errors.js";
import {
  choiceNumber,
  type CsvExportSettings,
  delimiterCode,
  ENCODINGS,
  type Occurrences,
  NumberReader,
} from "./csv-numbers.js";
import { namesCells, writeProblems } from "./csv-problems.js";
import { csvBytes } from "./csv-source.js";

const CHUNK_BYTES = 64 * 1024;

/** Cells written between two looks at the chunk's size. */
const BLOCK_CELLS = 4096;
const CONTENTS = ["values", "displayText", "formulaText"] as const;
const SCOPES = ["displayedCells", "allUsedCells"] as const;
const LINE_ENDS = ["crlf", "lf"] as const;

/** The cells to write: columns of the sheet, and its rows in the file's order. */
interface CellsToWrite {
  readonly columns: Uint32Array;
  readonly rowCount: number;
  readonly rowAt: (index: number) => number;
  readonly omittedByView: CsvExportReport["omittedByView"];
}

function cells_of_range(sheet: Sheet, range: Range): CellsToWrite {
  const first_row = Math.min(range.start.row, range.end.row);
  const last_row = Math.min(sheet.rowCount - 1, Math.max(range.start.row, range.end.row));
  const first_column = Math.min(range.start.col, range.end.col);
  const last_column = Math.min(sheet.columns.length - 1, Math.max(range.start.col, range.end.col));

  return {
    columns: Uint32Array.from(
      { length: Math.max(0, last_column - first_column + 1) },
      (_, index) => first_column + index,
    ),
    rowCount: Math.max(0, last_row - first_row + 1),
    rowAt: (index) => first_row + index,
    omittedByView: { rowCount: 0, columnCount: 0 },
  };
}

/** The cells in use; a column with one of the `names` counts as used. */
function cells_in_use(
  engine: StoreDataEngine,
  sheet: Sheet,
  is_displayed: boolean,
  names: number,
): CellsToWrite {
  const all_columns = Uint32Array.from(sheet.columns.keys());
  const all = engine.csvUsedSize(sheet.id, all_columns, undefined);
  if (!is_displayed) {
    return {
      columns: all_columns.subarray(0, Math.max(all.columns, names)),
      rowCount: all.rows,
      rowAt: (index) => index,
      omittedByView: { rowCount: 0, columnCount: 0 },
    };
  }

  const visible = Uint32Array.from(visibleColumns(sheet));
  const order = engine.viewOrder(sheet.id);
  const used = engine.csvUsedSize(sheet.id, visible, order);

  const shown_rows = order ? order.reduce((n, row) => n + Number(row < all.rows), 0) : all.rows;
  const shown_columns = visible.filter((column) => column < all.columns).length;

  return {
    columns: visible.subarray(0, Math.max(used.columns, names)),
    rowCount: used.rows,
    rowAt: order ? (index) => order[index]! : (index) => index,
    omittedByView: { rowCount: all.rows - shown_rows, columnCount: all.columns - shown_columns },
  };
}

function resolve_settings(options: CsvExportOptions): CsvExportSettings {
  const { encoding = "utf-8", lineEnd: line_end = "crlf", content = "values" } = options;
  return {
    delimiter: delimiterCode("csv-export", options.delimiter ?? ","),
    encoding: choiceNumber("csv-export", "encoding", encoding, ENCODINGS),
    hasLineFeedOnly: choiceNumber("csv-export", "lineEnd", line_end, LINE_ENDS) === 1,
    hasMark: options.byteOrderMark ?? true,
    content: choiceNumber("csv-export", "content", content, CONTENTS),
    prefixFormulaLikeText: options.prefixFormulaLikeText ?? false,
  };
}

function changed(sheet: SheetId): SheetwriteError {
  return new SheetwriteError(
    "export-failed",
    "csv-export",
    errorMessage(
      "csv-export-sheet-changed",
      "Sheetwrite: the workbook changed during the CSV export, so the file would mix old and new cells. Export it again.",
    ),
    { context: { sheet }, retryable: true },
  );
}

/** A file being written from one unchanged state of a sheet. */
class CsvFileWriter {
  private next_row = 0;
  private bytes = 0;
  private has_changed = false;
  private readonly forget: () => void;
  private readonly block_rows: number;

  private constructor(
    private readonly engine: StoreDataEngine,
    private readonly instance: EngineInstance,
    private readonly file: EngineCsvExport,
    private readonly cells: CellsToWrite,
    private readonly sheet: Sheet,
    private readonly options: CsvExportOptions,
    store: Store,
  ) {
    this.block_rows = Math.max(1, Math.floor(BLOCK_CELLS / Math.max(1, cells.columns.length)));
    this.forget = store.on("change", () => {
      this.has_changed = true;
    });
  }

  static async open(store: Store, options: CsvExportOptions): Promise<CsvFileWriter> {
    const settings = resolve_settings(options);
    const { scope = "displayedCells" } = options;
    const range = typeof scope === "object" ? scope.range : undefined;
    if (range === undefined) choiceNumber("csv-export", "scope", scope as string, SCOPES);
    await loadEngineFamilies(["csv"]);
    const engine = storeEngine(store);
    if (!engine) throw invalidOption("csv-export", "store", "must be a SheetwriteStore");

    const workbook = store.getWorkbook();
    const id = range?.sheet ?? options.sheet ?? workbook.activeSheet;
    const sheet = workbook.sheets.find((candidate) => candidate.id === id);
    if (!sheet) throw invalidOption("csv-export", "sheet", "must be a sheet of the workbook");
    const capability = store.queryCapability?.(id);
    if (capability?.status === "incomplete") throw new IncompleteDataError(id, capability);

    const cells = range
      ? cells_of_range(sheet, range)
      : cells_in_use(engine, sheet, scope !== "allUsedCells", options.headerRow?.length ?? 0);
    const file = engine.createCsvExport(id, cells.columns, settings);
    if (options.headerRow) file.names([...options.headerRow]);

    return new CsvFileWriter(engine, getEngine(), file, cells, sheet, options, store);
  }

  /** The file's next bytes; `undefined` after its end. */
  next(): Uint8Array | undefined {
    this.assert_unchanged();
    const { rowCount: row_count, rowAt: row_at } = this.cells;
    let pending = 0;
    while (this.next_row < row_count && pending < CHUNK_BYTES) {
      const start = this.next_row;
      const length = Math.min(this.block_rows, row_count - start);
      const rows = Uint32Array.from({ length }, (_, index) => row_at(start + index));
      pending = this.engine.writeCsvRows(this.file, this.sheet.id, rows);
      this.next_row += length;
    }

    const chunk = this.file.take();
    if (chunk.byteLength === 0) return undefined;

    this.bytes += chunk.byteLength;
    this.options.onProgress?.({ rowCount: this.next_row, byteCount: this.bytes });
    return chunk;
  }

  report(): CsvExportReport {
    const { cells, options } = this;
    const numbers = new NumberReader(this.file.problems());
    const formula_like: Occurrences = numbers.occurrences();
    const missing = numbers.occurrences();
    const name_cell = namesCells(this.sheet.name);
    const header_rows = options.headerRow ? 1 : 0;

    return {
      dataRowCount: cells.rowCount,
      columnCount: cells.columns.length,
      omittedByView: cells.omittedByView,
      problems: writeProblems(
        formula_like,
        missing,
        options.prefixFormulaLikeText ?? false,
        (row, column) =>
          row < header_rows
            ? undefined
            : name_cell(cells.rowAt(row - header_rows), cells.columns[column] ?? column),
      ),
    };
  }

  free(): void {
    this.forget();
    this.file.free();
  }

  private assert_unchanged(): void {
    if (this.has_changed || this.engine.isDisposed || getEngine() !== this.instance) {
      throw changed(this.sheet.id);
    }
  }
}

/**
 * Writes a sheet as a CSV or TSV file. The bytes are made while the stream is
 * read, so a sheet of any size needs little memory. By default the file reads
 * back as the same values; `content: "displayText"` writes what the cells show.
 *
 * Text is written exactly as it is. Set `prefixFormulaLikeText: true` when the file
 * holds text typed by people you don't trust and will be opened in a
 * spreadsheet app, which may run text such as `=1+1` as a formula.
 *
 * @example
 * ```ts
 * import { exportCsv, type Store } from "@sheetwrite/core";
 *
 * async function save(store: Store): Promise<Blob> {
 *   const file = exportCsv(store, { delimiter: ";" });
 *   const blob = await new Response(file.stream).blob();
 *   for (const problem of (await file.reportAfterRead).problems) console.warn(problem.message);
 *   return blob;
 * }
 * ```
 * @param store - The workbook; it must not change until the file is written.
 * @see openCsv
 */
export function exportCsv(store: Store, options: CsvExportOptions = {}): CsvExport {
  const { signal } = options;
  const report = Promise.withResolvers<CsvExportReport>();
  // A reader of the stream sees the same failure; `report` may go unread.
  report.promise.catch(() => {});

  const turns = new PageTurns();
  let writer: CsvFileWriter | undefined;
  const end = (): void => {
    writer?.free();
    writer = undefined;
  };

  const stream = new ReadableStream<Uint8Array>(
    {
      async pull(controller) {
        try {
          signal?.throwIfAborted();
          if (turns.isOver) await turns.pause();
          writer ??= await CsvFileWriter.open(store, options);
          signal?.throwIfAborted();
          const chunk = writer.next();
          if (chunk) {
            controller.enqueue(chunk);
            return;
          }

          report.resolve(writer.report());
          end();
          controller.close();
        } catch (error) {
          const failure = engineFailure(error);
          end();
          report.reject(failure);
          controller.error(failure);
        }
      },
      cancel(reason) {
        end();
        report.reject(reason ?? new DOMException("The export was canceled.", "AbortError"));
      },
    },
    { highWaterMark: 0 },
  );

  return {
    stream,
    reportAfterRead: report.promise,
    async readAllText() {
      const decoder = new TextDecoder(options.encoding ?? "utf-8");
      const parts: string[] = [];
      for await (const piece of csvBytes(stream).pieces) {
        parts.push(decoder.decode(piece, { stream: true }));
      }

      parts.push(decoder.decode());
      return parts.join("");
    },
  };
}
