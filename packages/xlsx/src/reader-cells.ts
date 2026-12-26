import type {
  Column,
  SheetSnapshot,
  SnapshotCell,
  Style,
  WorkbookSnapshot,
  XlsxWorkbookWarning,
} from "@sheetwrite/core";
import {
  cellA1,
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  shownFormat,
  type SnapshotCells,
  XlsxCells,
  type XlsxProblem,
  XlsxResourceError,
} from "@sheetwrite/core/codec";

import { canonicalJson } from "./canonical-json.js";
import type { CellRect } from "./cell-reference.js";
import { readerFailure } from "./reader-values.js";
import { checkAbort, emitWarning, type XlsxCodecContext } from "./resources.js";
import type { ParsedStyles } from "./styles.js";

/** More filled cells than this don't fit into a workbook. */
const FILLED_CELLS_MAX = DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxFilledCells;
/** Reads the cells of the file. The caller has to `dispose` them, or give them to a store. */
export async function readCells(
  data: Blob | ArrayBuffer | Uint8Array,
  unpacked_bytes: number,
  context: XlsxCodecContext,
): Promise<XlsxCells> {
  const bytes =
    data instanceof Uint8Array
      ? data
      : new Uint8Array(data instanceof Blob ? await data.arrayBuffer() : data);
  checkAbort(context);
  try {
    return await XlsxCells.read(bytes, cells_max(context), unpacked_bytes);
  } catch (error) {
    throw cells_failure(error, context);
  }
}

/** The engine counts while it reads, so a file with more cells fails early. */
function cells_max({ limits }: XlsxCodecContext): number {
  return Math.min(limits.maxCells, FILLED_CELLS_MAX);
}

/**
 * The engine names the part that failed: `file`, or `sheet` with the reason and its name. `cells`
 * says that the file has too many, and `rows` how many rows fit in a sheet that is too large.
 */
function cells_failure(error: unknown, context: XlsxCodecContext): unknown {
  if (!(error instanceof Error)) return error;
  if (error.message === "cells") {
    const limit = cells_max(context);
    return new XlsxResourceError("maxCells", limit, limit + 1, context.operation);
  }

  if (error.message.startsWith("rows ")) {
    const limit = Number(error.message.slice(5));
    return new XlsxResourceError("maxRowsPerSheet", limit, limit + 1, context.operation);
  }

  if (error.message.includes("nested too deeply")) {
    const { maxXmlDepth: limit } = context.limits;
    return new XlsxResourceError("maxXmlDepth", limit, limit + 1, context.operation);
  }

  if (!error.message.startsWith("file ")) return error;
  const { message } = JSON.parse(error.message.slice(5)) as XlsxProblem;
  return file_failure(message);
}

function file_failure(reason: string): unknown {
  try {
    return readerFailure(reason);
  } catch (failure) {
    return failure;
  }
}

/** The values in `area` with the number format each cell shows them in, row by row. */
export function valueCells(
  cells: XlsxCells,
  sheet: number,
  area: CellRect,
  styles: ParsedStyles,
): SnapshotCell[] {
  const found = cells.valuesIn(sheet, area);
  found.sort((left, right) => left.row - right.row || left.col - right.col);
  return found.map(({ row, col, format, value }) => {
    const number_format = styles.at(format).numberFormat;
    return {
      rowOffset: row,
      colOffset: col,
      value:
        typeof value === "object"
          ? { kind: "error", error: value.error }
          : { kind: "literal", value },
      ...(number_format === undefined ? {} : { style: { numberFormat: { code: number_format } } }),
    };
  });
}

/**
 * The codec's own code for each problem of the engine. A problem that isn't here is an
 * `unsupported-feature`, so that nothing new is lost in silence. `null` isn't reported.
 */
// Really wanted: the engine's problems as they are, with their own codes.
const SLOP_PROBLEM_WARNINGS: Readonly<Partial<Record<string, XlsxWorkbookWarning["code"] | null>>> =
  {
    "rich-text": "rich-text",
    "phonetic-text": "rich-text",
    "date-text": "unsupported-cell-value",
    "unknown-error-value": "unsupported-cell-value",
    "simplified-format": "format-loss",
    "data-table": "unsupported-feature",
    "overlapping-array": "unsupported-feature",
    "spill-needs-room": "unsupported-feature",
    "formula-not-loaded": "formula-loss",
    "outside-formula-not-loaded": "external-formula",
    "refused-formula": "formula-loss",
    "live-data-formula": "external-formula",
    "getting-data": "unsupported-feature",
    // The text is the same, and nobody can do anything about it.
    apostrophe: null,
    // TypeScript reads all of these itself and reports what it can't keep. Once `Workbook::open`
    // reads a subject in its place, that subject's problems must be shown here: also the details
    // that nothing reads, which come as "content-not-read".
    "unknown-format": null,
    "macro-name": null,
    "program-link": null,
    "unknown-total": null,
    "name-not-loaded": null,
    "table-not-loaded": null,
    "linked-workbook-not-loaded": null,
    "linked-values-not-loaded": null,
    "content-not-read": null,
    "calculation-content-not-read": null,
    "hidden-rows-not-read": null,
    "pivot-table-not-read": null,
    "excel-name-not-read": null,
    "edit-rules-not-read": null,
  };

/** Reports what the engine lost. The TypeScript readers and writers report the rest. */
export function warnProblems(
  problems: readonly XlsxProblem[],
  place: Pick<XlsxWorkbookWarning, "sheet" | "part">,
  context: XlsxCodecContext,
): void {
  for (const { code: found, message, location } of problems) {
    const code = SLOP_PROBLEM_WARNINGS[found];
    if (code === null) continue;
    emitWarning(context, {
      code: code ?? "unsupported-feature",
      message,
      ...place,
      // A sheet's name can have a `!` too, but a cell can't.
      ...(location === undefined ? {} : { cell: location.slice(location.lastIndexOf("!") + 1) }),
    });
  }
}

/** Reports what the engine read but could not keep. */
export function warnCellProblems(
  cells: XlsxCells,
  sheet_names: readonly string[],
  context: XlsxCodecContext,
): void {
  const [of_workbook = [], ...of_sheets] = cells.problems();
  // Only the texts that all sheets share belong to no sheet.
  warnProblems(of_workbook, { part: "xl/sharedStrings.xml" }, context);
  for (const [index, problems] of of_sheets.entries()) {
    warnProblems(problems, { sheet: sheet_names[index] }, context);
  }
}

/** Reports the array formulas that Sheetwrite keeps as formulas that spill. */
export function warnOldArrays(
  cells: XlsxCells,
  place: number,
  sheet: string,
  context: XlsxCodecContext,
): void {
  for (const { row, col } of cells.oldArrays(place)) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "Excel array formula (Ctrl+Shift+Enter) was read as a dynamic array that spills from its first cell",
      sheet,
      cell: cellA1(row, col),
    });
  }
}

/** The cells for the sheets of `snapshot`; `sheet_order` has each one's place in the file. */
export function cellsForSnapshot(
  cells: XlsxCells,
  sheets: readonly SheetSnapshot[],
  sheet_order: readonly number[],
  styles: ParsedStyles,
  context: XlsxCodecContext,
): SnapshotCells {
  const targets: (string | undefined)[] = Array.from({ length: cells.sheetNames().length });
  for (const [index, sheet] of sheets.entries()) {
    const place = sheet_order[index];
    if (place !== undefined && sheet.kind !== "dashboard") targets[place] = sheet.id;
  }

  return {
    cells,
    sheets: targets,
    styles: Array.from({ length: cells.formatCount() }, (_, format) => styles.formatAt(format)),
    onProblems: (problems) => {
      for (const [index, sheet] of sheets.entries()) {
        const found = problems[sheet_order[index] ?? -1] ?? [];
        warnProblems(found, { sheet: sheet.name }, context);
      }
    },
  };
}

/**
 * Leaves out the format of each cell that looks like its column, and the blank ones of these
 * cells. In the columns of `formats_from_type`, 0.8 wrote every cell without a format as
 * `General`, so such a cell has the number format of its column.
 */
export function trimCellStyles(
  { sheets, workbook }: WorkbookSnapshot,
  formats_from_type: ReadonlySet<Column>,
): void {
  // Many cells share few formats, so each is sorted once.
  const canonical = new Map<string, string>();
  const canonical_text = (style: Style): string => {
    const text = JSON.stringify(style);
    const known = canonical.get(text) ?? canonicalJson(style);
    canonical.set(text, known);
    return known;
  };

  for (const { cells: blocks, columns } of sheets) {
    const of_columns = columns.map((column) => shownFormat(null, column, workbook.plainStyle));
    const texts = of_columns.map(canonicalJson);

    for (const block of blocks) {
      block.cells = block.cells.filter((cell) => {
        if (cell.style == null) return true;

        const col = block.startCol + cell.colOffset;
        const column = columns[col];
        const number_format = of_columns[col]?.numberFormat;
        if (
          cell.style.numberFormat === undefined &&
          number_format !== undefined &&
          column !== undefined &&
          formats_from_type.has(column)
        ) {
          cell.style = { ...cell.style, numberFormat: number_format };
        }
        if (canonical_text(cell.style) !== texts[col]) return true;

        delete cell.style;
        return cell.value.kind !== "literal" || cell.value.value !== null;
      });
    }
  }
}
