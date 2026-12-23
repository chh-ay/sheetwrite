import type { CellStyle, Column, SheetSnapshot, SnapshotCell } from "@sheetwrite/core";
import {
  cellA1,
  cellLook,
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  type SnapshotCells,
  styleKey,
  type XlsxCellProblem,
  XlsxCells,
  XlsxResourceError,
} from "@sheetwrite/core/codec";
import { formulaCallsExternalData } from "@sheetwrite/core/external-links";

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
      ...(number_format === undefined ? {} : { style: { numberFormat: number_format } }),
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

/**
 * Whether the column's style would show in a cell with the style `own`, as it does not in Excel.
 * The two settings whose default has a name, `General` and `middle`, don't count.
 */
function shows_column(column: Column | undefined, own: CellStyle | undefined): boolean {
  const { numberFormat: _format, verticalAlign: _align, ...rest } = cellLook(column);
  return Object.keys(rest).some((key) => own?.[key as keyof CellStyle] === undefined);
}

/** Whether the column's text stands elsewhere than in the middle, the default. */
function aligns_vertically(column: Column | undefined): boolean {
  return (cellLook(column).verticalAlign ?? "middle") !== "middle";
}

/** The formats that lack something the style of a column has in which a cell uses them. */
function formats_ignoring_columns(
  cells: XlsxCells,
  sheets: readonly SheetSnapshot[],
  sheet_order: readonly number[],
  styles: ParsedStyles,
): ReadonlySet<number> {
  const found = new Set<number>();
  for (const [index, { columns }] of sheets.entries()) {
    const place = sheet_order[index];
    if (place === undefined) continue;

    for (const [col, formats] of cells.columnFormats(place)) {
      for (const format of formats) {
        if (shows_column(columns[col], styles.at(format).style)) found.add(format);
      }
    }
  }
  return found;
}

/**
 * The style of each cell format of the file. In Excel a cell shows nothing of its column's format.
 * Here its style stands over the column's, so what the column has and the cell doesn't has to be
 * said: `General` and `middle` where some column has another one, and `ignoresColumn` for the rest.
 */
function whole_styles(
  sheets: readonly SheetSnapshot[],
  format_count: number,
  styles: ParsedStyles,
  ignoring_columns: ReadonlySet<number>,
): (CellStyle | undefined)[] {
  const columns = sheets.flatMap((sheet) => sheet.columns);
  const has_number_formats = columns.some((column) => cellLook(column).numberFormat !== undefined);
  const has_vertical = columns.some(aligns_vertically);

  return Array.from({ length: format_count }, (_, format) => {
    const { style, numberFormat: number_format } = styles.at(format);
    const shown_format = number_format ?? (has_number_formats ? "General" : undefined);
    const is_middle = has_vertical && style?.verticalAlign === undefined;
    const whole: CellStyle = {
      ...structuredClone(style),
      ...(is_middle ? { verticalAlign: "middle" } : {}),
      ...(shown_format === undefined ? {} : { numberFormat: shown_format }),
      ...(ignoring_columns.has(format) ? { ignoresColumn: true } : {}),
    };
    return Object.keys(whole).length > 0 ? whole : undefined;
  });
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

  const ignoring_columns = formats_ignoring_columns(cells, sheets, sheet_order, styles);
  return {
    cells,
    sheets: targets,
    styles: whole_styles(sheets, cells.formatCount(), styles, ignoring_columns),
    onProblem: ({ kind, name, cell, formula }) => {
      if (kind === "spillRoom") {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `The result of a formula needs more than ${SPILL_CELLS_MAX} new cells and shows #SPILL!`,
          sheet: name,
        });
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
 * Takes out of the cells' styles what their column says anyway, since each cell format has one
 * style for all columns. Blank cells that look like their column go too. In the columns of
 * `formats_from_type`, 0.8 wrote every cell without a format as `General`, so that goes as well.
 */
export function trimCellStyles(
  sheets: readonly SheetSnapshot[],
  formats_from_type: ReadonlySet<Column>,
): void {
  for (const { cells: blocks, columns } of sheets) {
    for (const block of blocks) {
      block.cells = block.cells.filter((cell) => {
        const { style, value } = cell;
        if (style === undefined) return true;

        const column = columns[block.startCol + cell.colOffset];
        const { numberFormat: format = "General" } = style;
        const follows_type =
          format === "General" && column !== undefined && formats_from_type.has(column);
        if (follows_type || format === (cellLook(column).numberFormat ?? "General")) {
          delete style.numberFormat;
        }
        if (!shows_column(column, style)) delete style.ignoresColumn;
        if (style.verticalAlign === "middle" && !aligns_vertically(column)) {
          delete style.verticalAlign;
        }
        if (Object.keys(style).length === 0) delete cell.style;

        const is_blank = value.kind === "literal" && value.value === null;
        if (!is_blank) return true;
        return styleKey(cellLook(column, style)) !== styleKey(cellLook(column));
      });
    }
  }
}
