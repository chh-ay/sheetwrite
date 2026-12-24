/**
 * The first picture of a sheet with a formula that needs engine code that
 * isn't there yet: the same options without anything that calculates. All
 * formulas are out, not only the waiting one, so no cell can show a number
 * that came from an empty cell. Their cells show the result the document has
 * saved, or nothing, until the real grid comes.
 */

import { isStore } from "./store/engine-registry.js";
import type { CellValue } from "./types/cell.js";
import type { ColumnarData } from "./types/data.js";
import type { CellBlock, Sheet, WorkbookSnapshot } from "./types/document.js";
import type { CreateGridOptions } from "./types/grid-start.js";

const EMPTY: CellValue = { kind: "literal", value: null };

function is_formula(value: unknown): boolean {
  return typeof value === "object" && value !== null && "kind" in value && value.kind === "formula";
}

/** `data` without its formulas; the same object when it has none. */
function data_without_formulas(data: ColumnarData): ColumnarData {
  let columns = data.columns;
  for (const [key, cells] of Object.entries(data.columns)) {
    // A typed array holds numbers only.
    if (!Array.isArray(cells) || !cells.some(is_formula)) continue;
    if (columns === data.columns) columns = { ...columns };
    columns[key] = cells.map((cell) => (is_formula(cell) ? null : cell));
  }
  return columns === data.columns ? data : { ...data, columns };
}

function block_without_formulas(block: CellBlock): CellBlock {
  if (!block.cells.some(({ value }) => is_formula(value))) return block;
  return {
    ...block,
    cells: block.cells.map((cell) => {
      if (!is_formula(cell.value)) return cell;
      const { saved, ...rest } = cell;
      return { ...rest, value: saved ?? EMPTY };
    }),
  };
}

/** The first try may have stopped before it checked the whole document. */
function has_readable_cells(document: object): document is WorkbookSnapshot {
  const { sheets }: { sheets?: unknown } = document;
  return (
    Array.isArray(sheets) &&
    sheets.every(
      (sheet) =>
        Array.isArray(sheet?.cells) &&
        sheet.cells.every(
          (block: Partial<CellBlock> | null) =>
            Array.isArray(block?.cells) && block.cells.every((cell) => cell instanceof Object),
        ),
    )
  );
}

/** What a sheet of a workbook and one of a document have in common here. */
type SheetParts = Pick<
  Sheet,
  | "kind"
  | "sortKeys"
  | "filters"
  | "conditionalFormats"
  | "charts"
  | "pivots"
  | "slicers"
  | "spillHolders"
>;

/** Rows in the order of a formula's results, or hidden by them, and dashboards have no picture without them. */
function has_no_picture({ kind, sortKeys: sort_keys, filters }: SheetParts): boolean {
  return kind === "dashboard" || Boolean(sort_keys?.length) || Boolean(filters?.length);
}

/** `sheet` without what reads cells to show something of its own. */
function without_readers<S extends SheetParts>(sheet: S) {
  const {
    conditionalFormats: _formats,
    charts: _charts,
    pivots: _pivots,
    slicers: _slicers,
    spillHolders: _holders,
    ...rest
  } = sheet;
  return rest;
}

function snapshot_without_formulas(snapshot: WorkbookSnapshot): WorkbookSnapshot | undefined {
  if (snapshot.sheets.some(has_no_picture)) return undefined;

  let has_formulas = false;
  const sheets = snapshot.sheets.map((sheet) => {
    const cells = sheet.cells.map(block_without_formulas);
    has_formulas ||= cells.some((block, index) => block !== sheet.cells[index]);
    return { ...without_readers(sheet), cells };
  });
  return has_formulas ? { ...snapshot, sheets } : undefined;
}

/** `options` for the first picture, or undefined if there is none or no formula to take out. */
export function withoutFormulas(options: CreateGridOptions): CreateGridOptions | undefined {
  if (options.snapshot !== undefined) {
    if (!has_readable_cells(options.snapshot)) return undefined;
    const snapshot = snapshot_without_formulas(options.snapshot);
    return snapshot && { ...options, snapshot };
  }

  const { workbook, data } = options;
  if (data === undefined || isStore(workbook) || workbook.sheets.some(has_no_picture)) {
    return undefined;
  }
  const shown_data = data_without_formulas(data);
  if (shown_data === data) return undefined;
  const sheets = workbook.sheets.map(without_readers);
  return { ...options, workbook: { ...workbook, sheets }, data: shown_data };
}
