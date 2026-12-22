import { readdir, readFile } from "node:fs/promises";
import { basename, join } from "node:path";

import { initSheetwrite } from "../../packages/core/src/grid.js";
import { ERROR_SENTINELS } from "../../packages/core/src/store/wire-tags.js";
import type { CellValue } from "../../packages/core/src/types/cell.js";
import type { Range } from "../../packages/core/src/types/coordinates.js";
import type { WorkbookSnapshot } from "../../packages/core/src/types/document.js";
import { sheetwriteWorkbookBackend } from "../../packages/xlsx/src/index.js";
import type { CellResult, ConformanceCase, ConformanceResult } from "../conformance/types.js";
import { cellAddress, numberFact, textFact } from "./observe.js";
import type { CellInput, EngineCase, ExcelResult, Rect, Step } from "./types.js";

/** The size of the workbook a formula check runs in, as the compatibility check builds it. */
const CHECK_ROWS = 256;
const CHECK_COLS = 32;
/** Cells one write step of a workbook holds at most. */
const WRITE_ROWS = 2_000;
const WORKBOOK_FOLDERS = [
  "test/fixtures/excel-checks",
  "docs/src/test-fixtures/stored-tables",
  "packages/xlsx/test/fixtures",
  "bench/fixtures",
];

function scalar_fact(result: CellResult): string {
  if (result.type === "blank") return "";
  if (result.type === "number") return numberFact(result.value);
  if (result.type === "boolean") return result.value ? "TRUE" : "FALSE";
  return result.type === "string" ? textFact(result.value) : result.error;
}

/** What the target cell shows in Excel, when a reviewed capture of the check says so. */
function excel_result(entry: ConformanceCase, target: [number, number]): ExcelResult | undefined {
  const observation = entry.observations.find(
    ({ producer, status }) => producer === "excel-desktop" && status === "reviewed",
  );

  const result: ConformanceResult | undefined = observation?.result;
  if (!observation || !result || result.type === "workbook" || result.type === "unsupported")
    return;
  let value: string;

  if (result.type === "array") {
    const first = result.value[0]?.[0];
    if (typeof first !== "number") return;
    value = numberFact(first);
  } else value = scalar_fact(result);
  const [row, col] = target;
  return { step: 2, sheet: 0, row, col, value, source: observation.producerVersion };
}

/** One case for each formula check of the compatibility test set. */
export function conformanceCases(entries: readonly ConformanceCase[]): EngineCase[] {
  return entries.flatMap((entry): EngineCase[] => {
    const { formula, target, inputs = [], calculation } = entry;
    if (formula === undefined || target === undefined) return [];
    const address = cellAddress(target);
    const [row, col] = address;
    const steps: Step[] = [
      { op: "sheet", name: "Oracle", rows: CHECK_ROWS, cols: CHECK_COLS, storage: "dense" },
      write_cells(inputs.map(({ cell, value }) => [...cellAddress(cell), value])),
      { op: "write", sheet: 0, row, col, how: "cells", cells: [[{ f: formula }]] },
      { op: "text", formulas: [formula] },
    ];

    if (calculation) {
      steps.splice(1, 0, {
        op: "iterate",
        enabled: calculation.iterate,
        iterations: calculation.maxIterations,
        change: calculation.maxChange,
      });
    }

    const excel = calculation ? undefined : excel_result(entry, address);
    return [{ id: entry.id, family: "conformance", steps, ...(excel ? { excel } : {}) }];
  });
}

/** One block write of `inputs`; a check without inputs writes one empty cell. */
function write_cells(inputs: readonly [row: number, col: number, value: CellInput][]): Step {
  const rows = Math.max(1, ...inputs.map(([row]) => row + 1));
  const cols = Math.max(1, ...inputs.map(([, col]) => col + 1));
  const cells = Array.from({ length: rows }, (): CellInput[] => new Array(cols).fill(null));
  for (const [row, col, value] of inputs) (cells[row] as CellInput[])[col] = value;
  return { op: "write", sheet: 0, row: 0, col: 0, how: "block", cells };
}

function rect_of({ start, end }: Range): Rect {
  return {
    row: start.row,
    col: start.col,
    rows: end.row - start.row + 1,
    cols: end.col - start.col + 1,
  };
}

/** A workbook the repository holds as the steps that load it, in the order the grid loads one. */
function workbook_steps(snapshot: WorkbookSnapshot): Step[] {
  const { sheets, workbook } = snapshot;
  const index = new Map(sheets.map(({ id }, position) => [id, position]));
  const position = (id: string): number => index.get(id) ?? 0;
  /** The definitions name sheets by id; a case names them by position. */
  const renamed = <Value>(value: Value): Value =>
    JSON.parse(
      JSON.stringify(value, (key, held: unknown) =>
        key === "sheet" && typeof held === "string" ? `s${position(held)}` : held,
      ),
    );
  const input = (value: CellValue): CellInput => {
    if (value.kind === "formula") return { f: value.src };
    if (value.kind === "error") return { e: ERROR_SENTINELS.indexOf(value.error) };
    if (value.kind === "literal") return value.value;
    return { r: [position(value.target.sheet), value.target.row, value.target.col] };
  };

  const steps: Step[] = sheets.map(({ name, rowCount: row_count, columns }) => ({
    op: "sheet",
    name,
    rows: row_count,
    cols: columns.length,
    storage: "dense",
  }));

  if (workbook.externalLinks?.length) steps.push({ op: "links", links: workbook.externalLinks });
  for (const {
    id,
    columns,
    name,
    range,
    headerRow: header_row,
    totalsRow: totals_row,
  } of sheets.flatMap(({ tables = [] }) => tables)) {
    steps.push({
      op: "table",
      id,
      name,
      sheet: position(range.sheet),
      rect: rect_of(range),
      header: header_row,
      totals: totals_row,
      columns: columns.map((column) => column.name),
    });
  }

  for (const entry of workbook.namedRanges ?? []) {
    const scope = entry.scope === undefined ? null : position(entry.scope);
    const target =
      entry.range === undefined
        ? { formula: entry.formula }
        : { sheet: position(entry.range.sheet), rect: rect_of(entry.range) };
    steps.push({ op: "name", name: entry.name, scope, target });
  }

  if (workbook.calculation) {
    const { iterate, maxIterations: max_iterations, maxChange: max_change } = workbook.calculation;
    steps.push({ op: "iterate", enabled: iterate, iterations: max_iterations, change: max_change });
  }

  for (const [sheet, { cells: blocks }] of sheets.entries()) {
    for (const block of blocks) {
      const grid = Array.from({ length: block.rowCount }, (): CellInput[] =>
        new Array(block.colCount).fill(null),
      );

      for (const { rowOffset: row, colOffset: col, value } of block.cells) {
        (grid[row] as CellInput[])[col] = input(value);
      }

      for (let from = 0; from < grid.length; from += WRITE_ROWS) {
        const cells = grid.slice(from, from + WRITE_ROWS);
        const row = block.startRow + from;
        steps.push({ op: "write", sheet, row, col: block.startCol, how: "page", cells });
      }
    }
  }

  if (workbook.dataModel) steps.push({ op: "model", model: workbook.dataModel });
  for (const [sheet, { pivots }] of sheets.entries()) {
    if (pivots?.length) steps.push({ op: "pivots", sheet, pivots: renamed(pivots) });
  }

  return steps;
}

export interface RecordedWorkbook {
  name: string;
  steps: Step[];
}

/** Every workbook of the repository that opens; the names of the others, with the reason. */
export async function readWorkbooks(
  root: string,
): Promise<{ workbooks: RecordedWorkbook[]; refused: string[] }> {
  await initSheetwrite();
  const workbooks: RecordedWorkbook[] = [];
  const refused: string[] = [];

  for (const folder of WORKBOOK_FOLDERS) {
    const files = (await readdir(join(root, folder))).filter((file) => /\.xls[xm]$/.test(file));
    for (const file of files.sort()) {
      const name = basename(file);
      try {
        const bytes = new Uint8Array(await readFile(join(root, folder, file)));
        const snapshot = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes);
        workbooks.push({ name, steps: workbook_steps(snapshot) });
      } catch (error) {
        refused.push(`${name}: ${error instanceof Error ? error.message : String(error)}`);
      }
    }
  }

  return { workbooks, refused };
}
