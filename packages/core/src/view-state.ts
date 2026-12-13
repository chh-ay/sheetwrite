import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import type { CellAddress, Range, Selection, SheetId } from "./types/coordinates.js";
import type { GridViewState, ScrollPosition, SheetViewState } from "./types/view-state.js";

/** A scroll position at the sheet's first cell. */
export const SCROLL_START: ScrollPosition = { row: 0, col: 0, rowOffset: 0, colOffset: 0 };

/** `selection` on `sheet`, with each row and column mapped. */
export function mapSelection(
  selection: Selection,
  sheet: SheetId,
  row: (row: number) => number,
  col: (col: number) => number,
): Selection {
  const cell = (address: CellAddress): CellAddress => ({
    sheet,
    row: row(address.row),
    col: col(address.col),
  });
  const range = ({ start, end }: Range): Range => ({
    sheet,
    start: { row: row(start.row), col: col(start.col) },
    end: { row: row(end.row), col: col(end.col) },
  });
  const active = selection.kind !== "cell" &&
    selection.active && { active: cell(selection.active) };
  switch (selection.kind) {
    case "cell":
      return { kind: "cell", addr: cell(selection.addr) };
    case "range":
      return { kind: "range", range: range(selection.range), ...active };
    case "row":
      return { kind: "row", sheet, row: row(selection.row), ...active };
    case "column":
      return { kind: "column", sheet, col: col(selection.col), ...active };
    case "multi":
      return { kind: "multi", ranges: selection.ranges.map(range), ...active };
  }
}

/**
 * `value` as a view state, checked whole before any of it applies: a value
 * that is not one throws a `SheetwriteError` naming the first field that is
 * wrong. Sheets it names that the workbook lacks are the caller's to skip.
 */
export function parseViewState(value: unknown): GridViewState {
  const state = record(value, "the view state");
  if (state.version !== 1) fail("version must be 1");
  const active_sheet = text(state.activeSheet, "activeSheet");
  if (!Array.isArray(state.sheets)) fail("sheets must be an array");
  const seen = new Set<SheetId>();
  const sheets = state.sheets.map((entry: unknown, index): SheetViewState => {
    const path = `sheets[${index}]`;
    const view = record(entry, path);
    const sheet = text(view.sheet, `${path}.sheet`);
    if (seen.has(sheet)) fail(`${path}.sheet lists sheet ${JSON.stringify(sheet)} twice`);
    seen.add(sheet);
    const scroll = record(view.scroll, `${path}.scroll`);
    return {
      sheet,
      selection: view.selection === null ? null : selection_of(view.selection, `${path}.selection`),
      scroll: {
        row: index_of(scroll.row, `${path}.scroll.row`),
        col: index_of(scroll.col, `${path}.scroll.col`),
        rowOffset: offset_of(scroll.rowOffset, `${path}.scroll.rowOffset`),
        colOffset: offset_of(scroll.colOffset, `${path}.scroll.colOffset`),
      },
      zoom: zoom_of(view.zoom, `${path}.zoom`),
    };
  });
  return { version: 1, activeSheet: active_sheet, sheets };
}

function selection_of(value: unknown, path: string): Selection {
  const selection = record(value, path);
  const sheet = "" as SheetId;
  const active =
    selection.active === undefined ? {} : { active: cell_of(selection.active, `${path}.active`) };
  switch (selection.kind) {
    case "cell":
      return { kind: "cell", addr: cell_of(selection.addr, `${path}.addr`) };
    case "range":
      return { kind: "range", range: range_of(selection.range, `${path}.range`), ...active };
    case "row":
      return { kind: "row", sheet, row: index_of(selection.row, `${path}.row`), ...active };
    case "column":
      return { kind: "column", sheet, col: index_of(selection.col, `${path}.col`), ...active };
    case "multi": {
      const ranges = selection.ranges;
      if (!Array.isArray(ranges) || ranges.length === 0) {
        fail(`${path}.ranges must be a non-empty array`);
      }
      return {
        kind: "multi",
        ranges: ranges.map((range: unknown, index) => range_of(range, `${path}.ranges[${index}]`)),
        ...active,
      };
    }
    default:
      fail(`${path}.kind must be "cell", "range", "row", "column" or "multi"`);
  }
}

function cell_of(value: unknown, path: string): CellAddress {
  const cell = record(value, path);
  return {
    sheet: "" as SheetId,
    row: index_of(cell.row, `${path}.row`),
    col: index_of(cell.col, `${path}.col`),
  };
}

function range_of(value: unknown, path: string): Range {
  const range = record(value, path);
  const start = record(range.start, `${path}.start`);
  const end = record(range.end, `${path}.end`);
  return {
    sheet: "" as SheetId,
    start: {
      row: index_of(start.row, `${path}.start.row`),
      col: index_of(start.col, `${path}.start.col`),
    },
    end: { row: index_of(end.row, `${path}.end.row`), col: index_of(end.col, `${path}.end.col`) },
  };
}

function record(value: unknown, path: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    fail(`${path} must be an object`);
  }
  return value as Record<string, unknown>;
}

function text(value: unknown, path: string): SheetId {
  if (typeof value !== "string" || value === "") fail(`${path} must be a sheet id`);
  return value as SheetId;
}

function index_of(value: unknown, path: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    fail(`${path} must be a whole number of 0 or more`);
  }
  return value as number;
}

function offset_of(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    fail(`${path} must be a number of 0 or more`);
  }
  return value;
}

function zoom_of(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    fail(`${path} must be a number above 0`);
  }
  return value;
}

function fail(reason: string): never {
  throw new SheetwriteError(
    "invalid-argument",
    "view-state",
    errorMessage("view-state-invalid", `The view state cannot be restored: ${reason}.`),
  );
}
