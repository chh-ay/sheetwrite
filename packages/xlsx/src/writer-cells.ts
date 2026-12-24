import type {
  CellErrorCode,
  CellScalar,
  MergeRange,
  SheetSnapshot,
  SnapshotCell,
  Style,
} from "@sheetwrite/core";
import type { XlsxCellToWrite } from "@sheetwrite/core/codec";
import { formulaCallsExternalData } from "@sheetwrite/core/external-links";

import { formulaSpelling, formulaTable } from "./formula.js";
import type { XlsxCodecContext } from "./resources.js";
import type { StylesRegistry } from "./styles.js";
import type { AbsoluteCell } from "./writer.js";

export function quotedSheet(name: string): string {
  return `'${name.replaceAll("'", "''")}'`;
}

function without_equals(formula: string): string {
  return formula.startsWith("=") ? formula.slice(1) : formula;
}

/** How a formula cell is saved. Only `formula` stays a formula in the file. */
export type SavedFormula =
  | { readonly kind: "formula"; readonly text: string; readonly array: boolean }
  | { readonly kind: "external"; readonly text: string }
  | { readonly kind: "refused"; readonly text: string; readonly reason: string };

export function savedFormula(
  sheet: SheetSnapshot,
  value: Extract<SnapshotCell["value"], { kind: "formula" }>,
  at: Pick<AbsoluteCell, "row" | "col">,
  context: XlsxCodecContext,
): SavedFormula {
  const typed = without_equals(value.src);
  if (formulaCallsExternalData(typed)) return { kind: "external", text: typed };
  const reason = context.refusedFormulas?.get(value.src);
  if (reason !== undefined) return { kind: "refused", text: typed, reason };
  const table = formulaTable(sheet, value.src, at.row, at.col);
  let text = without_equals(formulaSpelling(context.formulas, value.src, table));
  text = context.externalFormula?.(text) ?? text;
  text = context.modelFormula?.(text, sheet.name) ?? text;
  return { kind: "formula", text, array: context.arrayFormulas?.has(value.src) === true };
}

function hyperlink_row_styles(
  sheet: SheetSnapshot,
  styles: StylesRegistry,
): (row: number, cells: readonly AbsoluteCell[]) => readonly AbsoluteCell[] {
  const pending = (sheet.hyperlinks ?? [])
    .flatMap(({ ranges }) => ranges)
    .sort((left, right) => left.start.row - right.start.row);
  let next = 0;
  let active: typeof pending = [];
  return (row, cells) => {
    active = active.filter((range) => range.end.row >= row);
    while (next < pending.length) {
      const range = pending[next];
      if (!range || range.start.row > row) break;
      next += 1;
      if (range.end.row >= row) active.push(range);
    }

    if (active.length === 0 || cells.length === 0) return cells;
    const overlays = new Map<number, AbsoluteCell>();
    for (const { start, end } of active) {
      let low = 0;
      let high = cells.length;
      while (low < high) {
        const middle = Math.floor((low + high) / 2);
        const cell = cells[middle];
        if (cell && cell.col < start.col) low = middle + 1;
        else high = middle;
      }
      for (let index = low; index < cells.length; index++) {
        const cell = overlays.get(index) ?? cells[index];
        if (!cell || cell.col > end.col) break;
        // A format of its own hides a link's look, as in the grid.
        if (cell.source.style != null) continue;

        const shown = styles.shown(null, sheet.columns[cell.col]);
        const style: Style = {
          ...shown,
          font: { ...shown.font, color: "#0563c1", underline: "single" },
        };
        overlays.set(index, { ...cell, source: { ...cell.source, style } });
      }
    }
    return overlays.size === 0 ? cells : cells.map((cell, index) => overlays.get(index) ?? cell);
  };
}

/** The value of a cell that isn't a formula. */
function written_value(value: SnapshotCell["value"]): CellScalar | { error: CellErrorCode } {
  if (value.kind === "literal") return value.value;
  return value.kind === "error" ? { error: value.error } : null;
}

/** `cells` of a sheet that no store has, as the file gets them. */
export function plainCells(
  sheet: SheetSnapshot,
  cells: readonly AbsoluteCell[],
  styles: StylesRegistry,
): XlsxCellToWrite[] {
  return cells.map(({ row, col, source }) => ({
    row,
    col,
    format: styles.cellStyleId(sheet.columns[col]!, source.style),
    value: written_value(source.value),
  }));
}

/**
 * The cells of `sheet` that the file shows in another way than the store, by row and column: the
 * outputs of pivot tables that `shown` adds, and links, which get the colour and line of a link. A
 * pivot whose current output is in the store keeps it. `pivot_areas` is where the store shows output.
 */
export function cellsShownOtherwise(
  sheet: SheetSnapshot,
  shown: SheetSnapshot,
  pivot_areas: readonly MergeRange[],
  styles: StylesRegistry,
  has_outputs: boolean,
): XlsxCellToWrite[] {
  // `withSavedOutput` adds its outputs after the sheet's own blocks.
  const added = shown.cells.slice(sheet.cells.length).map((block) => ({
    r0: block.startRow,
    c0: block.startCol,
    r1: block.startRow + block.rowCount - 1,
    c1: block.startCol + block.colCount - 1,
  }));
  // The store's own output may reach further than an added one, and the file must not have the rest.
  // Without outputs in the export's content, the pivot's part says nothing of the store's either.
  const hidden = pivot_areas.filter(
    ({ r0, c0 }) => !has_outputs || added.some((area) => area.r0 === r0 && area.c0 === c0),
  );
  const areas = [...hidden, ...added];
  const has_links = (sheet.hyperlinks?.length ?? 0) > 0;
  if (areas.length === 0 && !has_links) return [];

  const rows = sheetRows(shown);

  const found = new Map<number, Map<number, XlsxCellToWrite>>();
  const put = (cell: XlsxCellToWrite): void => {
    const row = found.get(cell.row) ?? new Map<number, XlsxCellToWrite>();
    row.set(cell.col, cell);
    found.set(cell.row, row);
  };
  if (has_links) {
    const link_styles = hyperlink_row_styles(shown, styles);
    for (const [row, cells] of [...rows].sort(([left], [right]) => left - right)) {
      const linked = link_styles(row, cells);
      for (const [index, { col, source }] of linked.entries()) {
        if (source === cells[index]?.source) continue;
        const format = styles.cellStyleId(shown.columns[col]!, source.style);
        put({ row, col, format, value: undefined });
      }
    }
  }

  for (const { r0, c0, r1, c1 } of areas) {
    for (let row = r0; row <= Math.min(r1, sheet.rowCount - 1); row++) {
      const held = new Map(rows.get(row)?.map((cell) => [cell.col, cell]));
      for (let col = c0; col <= Math.min(c1, sheet.columns.length - 1); col++) {
        const cell = held.get(col);
        if (cell?.source.value.kind === "formula") continue;
        const format =
          found.get(row)?.get(col)?.format ??
          (cell ? styles.cellStyleId(shown.columns[col]!, cell.source.style) : 0);
        put({ row, col, format, value: cell ? written_value(cell.source.value) : null });
      }
    }
  }

  return [...found]
    .sort(([left], [right]) => left - right)
    .flatMap(([, cells]) => [...cells.values()].sort((left, right) => left.col - right.col));
}

/** The cells of a sheet by row, those of a row in no fixed order. */
export function sheetRows(sheet: SheetSnapshot): Map<number, AbsoluteCell[]> {
  const by_row = new Map<number, AbsoluteCell[]>();
  // Blocks list their cells row by row, so most cells join the previous cell's row.
  let last_row = -1;
  let row_cells: AbsoluteCell[] = [];
  for (const block of sheet.cells) {
    for (const source of block.cells) {
      const row = block.startRow + source.rowOffset;
      const col = block.startCol + source.colOffset;
      if (row < 0 || row >= sheet.rowCount || col < 0 || col >= sheet.columns.length) continue;
      if (row !== last_row) {
        last_row = row;
        const known = by_row.get(row);
        row_cells = known ?? [];
        if (known === undefined) by_row.set(row, row_cells);
      }
      row_cells.push({ row, col, source });
    }
  }
  return by_row;
}
