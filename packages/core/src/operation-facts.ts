// What each document operation addresses: its sheet, the cells it edits and
// whether it moves rows or columns. Every layer that classifies operations
// (the store, its policies, rebasing, history, the grid and the clipboard)
// asks here, so a new operation kind is described once.

import { cellRange, normalizedRange } from "./store/ranges.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/** Operations on the workbook as a whole rather than on one sheet. */
type WorkbookOp = Extract<
  DocumentOp,
  {
    op:
      | "setNamedRange"
      | "removeNamedRange"
      | "setCalculation"
      | "setExternalLinks"
      | "setRelationship"
      | "removeRelationship"
      | "setMeasure"
      | "removeMeasure"
      | "setDateTable"
      | "removeDateTable"
      | "setCalculatedColumn"
      | "removeCalculatedColumn"
      | "setHierarchy"
      | "removeHierarchy"
      | "setQuery"
      | "removeQuery"
      | "addMedia";
  }
>;

/** The sheet an operation edits; null for an operation on the whole workbook. */
export function patchSheetId(patch: Exclude<DocumentOp, WorkbookOp>): SheetId;
export function patchSheetId(patch: DocumentOp): SheetId | null;
export function patchSheetId(patch: DocumentOp): SheetId | null {
  switch (patch.op) {
    case "set":
    case "setNote":
      return patch.addr.sheet;
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "setRangeStyle":
    case "clearRange":
    case "permuteRows":
    case "moveCells":
      return patch.range.sheet;
    case "addTable":
      return patch.table.range.sheet;
    case "setNamedRange":
    case "removeNamedRange":
    case "setCalculation":
    case "setExternalLinks":
    case "setRelationship":
    case "removeRelationship":
    case "setMeasure":
    case "removeMeasure":
    case "setDateTable":
    case "removeDateTable":
    case "setCalculatedColumn":
    case "removeCalculatedColumn":
    case "setHierarchy":
    case "removeHierarchy":
    case "setQuery":
    case "removeQuery":
    case "addMedia":
      return null;
    case "addSheet":
      return patch.sheet.id;
    default:
      return patch.sheet;
  }
}

/** The row and column inserts, removals and moves, which shift every cell after them. */
export type AxisEditOp = Extract<
  DocumentOp,
  { op: "addRows" | "removeRows" | "moveRows" | "addColumns" | "removeColumns" | "moveColumns" }
>;

export function isAxisEdit(patch: DocumentOp): patch is AxisEditOp {
  switch (patch.op) {
    case "addRows":
    case "removeRows":
    case "moveRows":
    case "addColumns":
    case "removeColumns":
    case "moveColumns":
      return true;
    default:
      return false;
  }
}

/** The row inserts, removals and moves, after which rows have other numbers. */
export type RowEditOp = Extract<AxisEditOp, { op: "addRows" | "removeRows" | "moveRows" }>;

export function isRowEdit(patch: DocumentOp): patch is RowEditOp {
  return patch.op === "addRows" || patch.op === "removeRows" || patch.op === "moveRows";
}

/**
 * The cells whose value, style or note `patch` edits where they are, as the
 * operation names them; null for every other operation, `moveCells` included.
 */
export function editedCells(patch: DocumentOp): Range | null {
  switch (patch.op) {
    case "set":
    case "setNote":
      return cellRange(patch.addr);
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "setRangeStyle":
    case "clearRange":
    case "permuteRows":
      return patch.range;
    default:
      return null;
  }
}

/** The sheets where `patch` moves cells between rows or columns that stay. */
export function movedCellSheets(patch: DocumentOp): readonly SheetId[] {
  if (patch.op === "permuteRows") return [patch.range.sheet];
  return patch.op === "moveCells" ? [patch.range.sheet, patch.to.sheet] : [];
}

/** What must be loaded before `patch` applies. The switch is exhaustive: a new operation states its need. */
export function cellsReadToApply(patch: DocumentOp): readonly Range[] | "sheet" {
  switch (patch.op) {
    case "setRangeStyle":
    case "clearRange":
    case "permuteRows":
      return [normalizedRange(patch.range)];
    case "moveCells":
      return movedCellBounds(patch);
    case "removeRows":
    case "moveRows":
    case "removeColumns":
    case "moveColumns":
      return "sheet";
    case "setSheetMeta": {
      const { sortKeys: sort_keys, filters, autoFilter: auto_filter } = patch.patch;
      return sort_keys?.length || filters?.length || auto_filter != null ? "sheet" : [];
    }
    case "updateTable":
      return patch.patch.columns?.some((column) => column.filter !== undefined) ? "sheet" : [];
    case "set":
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "setNote":
    case "addRows":
    case "addColumns":
    case "setColumn":
    case "setRowMeta":
    case "addMerge":
    case "removeMerge":
    case "addSheet":
    case "removeSheet":
    case "renameSheet":
    case "moveSheet":
    case "setSheetVisibility":
    case "addTable":
    case "removeTable":
    case "setValidationRule":
    case "removeValidationRule":
    case "setHyperlink":
    case "removeHyperlink":
    case "setProtectedRange":
    case "removeProtectedRange":
    case "setSpillHolders":
    case "setNamedRange":
    case "removeNamedRange":
    case "setCalculation":
    case "setExternalLinks":
    case "setRelationship":
    case "removeRelationship":
    case "setMeasure":
    case "removeMeasure":
    case "setDateTable":
    case "removeDateTable":
    case "setCalculatedColumn":
    case "removeCalculatedColumn":
    case "setHierarchy":
    case "removeHierarchy":
    case "setQuery":
    case "removeQuery":
    case "setChart":
    case "removeChart":
    case "setPivot":
    case "removePivot":
    case "setSlicer":
    case "removeSlicer":
    case "addMedia":
    case "setPicture":
    case "removePicture":
    case "setDashboardItem":
    case "removeDashboardItem":
      return [];
  }
}

/**
 * The cells whose contents `patch` writes, which pivot output may own; null
 * for operations that write no cell contents, such as a style-only clear.
 */
export function pivotWrittenRange(patch: DocumentOp): Range | null {
  if (patch.op === "setNote" || patch.op === "setRangeStyle") return null;
  if (patch.op === "clearRange" && patch.contents === false) return null;
  return editedCells(patch);
}

/** The block of cells a `moveCells` operation lands on. */
export function movedBlock(patch: Extract<DocumentOp, { op: "moveCells" }>): Range {
  const from = normalizedRange(patch.range);
  return {
    sheet: patch.to.sheet,
    start: { row: patch.to.row, col: patch.to.col },
    end: {
      row: patch.to.row + from.end.row - from.start.row,
      col: patch.to.col + from.end.col - from.start.col,
    },
  };
}

/**
 * The cells a `moveCells` operation reads or writes: the block and where it
 * lands, or for a shift one range from the first of them to the last, which
 * also holds the cells a deletion closes between them.
 */
export function movedCellBounds(patch: Extract<DocumentOp, { op: "moveCells" }>): Range[] {
  const from = normalizedRange(patch.range);
  const to = movedBlock(patch);
  if (patch.shift !== true) return [from, to];
  return [
    {
      sheet: from.sheet,
      start: {
        row: Math.min(from.start.row, to.start.row),
        col: Math.min(from.start.col, to.start.col),
      },
      end: { row: Math.max(from.end.row, to.end.row), col: Math.max(from.end.col, to.end.col) },
    },
  ];
}
