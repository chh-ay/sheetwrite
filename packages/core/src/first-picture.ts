/**
 * The first picture of a sheet whose formulas need engine code that isn't
 * there yet: the same options with the formulas taken out. Their cells show
 * the result the document has saved, or nothing, until the real grid comes.
 */

import type { CellValue } from "./types/cell.js";
import type { ColumnarData } from "./types/data.js";
import type { CellBlock, WorkbookSnapshot } from "./types/document.js";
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

function snapshot_without_formulas(snapshot: WorkbookSnapshot): WorkbookSnapshot {
  let has_formulas = false;
  const sheets = snapshot.sheets.map((sheet) => {
    const cells = sheet.cells.map(block_without_formulas);
    if (cells.every((block, index) => block === sheet.cells[index])) return sheet;
    has_formulas = true;
    const { spillHolders: _holders, ...rest } = sheet;
    return { ...rest, cells };
  });
  return has_formulas ? { ...snapshot, sheets } : snapshot;
}

/** `options` for the first picture, or undefined if there are no formulas to take out. */
export function withoutFormulas(options: CreateGridOptions): CreateGridOptions | undefined {
  if (options.snapshot !== undefined) {
    if (!has_readable_cells(options.snapshot)) return undefined;
    const snapshot = snapshot_without_formulas(options.snapshot);
    return snapshot === options.snapshot ? undefined : { ...options, snapshot };
  }
  if (options.data === undefined) return undefined;
  const data = data_without_formulas(options.data);
  return data === options.data ? undefined : { ...options, data };
}
