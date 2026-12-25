import type {
  Column,
  SheetSnapshot,
  SnapshotCell,
  Style,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import {
  cellA1,
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  shownFormat,
  type SnapshotCells,
  type XlsxCellProblem,
  XlsxCells,
  XlsxResourceError,
} from "@sheetwrite/core/codec";
import { formulaCallsExternalData } from "@sheetwrite/core/external-links";

import { canonicalJson } from "./canonical-json.js";
import type { CellRect } from "./cell-reference.js";
import { readerFailure } from "./reader-values.js";
import { checkAbort, emitWarning, type XlsxCodecContext } from "./resources.js";
import type { ParsedStyles } from "./styles.js";

/** More filled cells than this don't fit into a workbook. */
const FILLED_CELLS_MAX = DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxFilledCells;
/** The engine gives all sheets of a file together this many blank cells for spills. */
const SPILL_CELLS_MAX = 2_000_000;

/** The number of a link that the engine didn't read, as a file writes it: `[1]`. */
const READS_LINK = /\[\d+\]/;

function reads_outside(formula: string): boolean {
  return READS_LINK.test(formula) || formulaCallsExternalData(formula);
}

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

  return error.message.startsWith("file ") ? file_failure(error.message.slice(5)) : error;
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

const PROBLEM_WARNINGS: Partial<
  Record<
    XlsxCellProblem["kind"],
    readonly [code: "rich-text" | "unsupported-feature" | "unsupported-cell-value", message: string]
  >
> = {
  richText: ["rich-text", "Rich text formatting was flattened"],
  phoneticText: ["rich-text", "Phonetic guide text was omitted from the displayed text"],
  dateText: ["unsupported-cell-value", "Date text that is no date was kept as text"],
  unknownError: ["unsupported-cell-value", "Unknown Excel error was read as #VALUE!"],
  dataTable: [
    "unsupported-feature",
    "Excel data table was kept as the values it saved, which do not recalculate",
  ],
  overlappingArray: [
    "unsupported-feature",
    "Dynamic array overlaps another spill; the values saved in its cells were kept",
  ],
};

/** Reports what the engine read but could not keep. The TypeScript readers report the rest. */
export function warnCellProblems(
  cells: XlsxCells,
  sheet_names: readonly string[],
  context: XlsxCodecContext,
): void {
  for (const { kind, sheet, cell } of cells.problems()) {
    const warning = PROBLEM_WARNINGS[kind];
    if (warning === undefined) continue;
    const [code, message] = warning;
    const name = sheet === undefined ? undefined : sheet_names[sheet];
    emitWarning(context, {
      code,
      message,
      // Only the texts that all sheets share belong to no sheet.
      ...(name === undefined ? { part: "xl/sharedStrings.xml" } : { sheet: name }),
      ...(cell === undefined ? {} : { cell: cellA1(cell.row, cell.col) }),
    });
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
    onProblem: ({ kind, name, cell, formula }) => {
      if (kind === "spillRoom") {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `The result of a formula needs more than ${SPILL_CELLS_MAX} new cells and shows #SPILL!`,
          sheet: name,
        });
      }

      if (kind === "repaired") {
        emitWarning(context, { code: "unsupported-feature", message: name });
      }

      if (kind !== "formula") return;
      emitWarning(context, {
        code: reads_outside(formula) ? "external-formula" : "formula-loss",
        message: `Formula ${formula} can't be calculated here; the cell keeps its saved value, or the formula if the file has no value`,
        sheet: name,
        cell,
      });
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
