import type { Cell } from "#grid/state";
import type { Sheet } from "#workbook/sheet";

/** `C:D` stays whole when rows are inserted. */
export type Whole = "rows" | "columns" | null;

export interface Area {
  readonly first: Cell;
  readonly last: Cell;
  readonly whole: Whole;
}

export interface Selection {
  /** They may overlap. The last one is extended. */
  readonly areas: readonly [...Area[], Area];
  /** It lies in one of the areas, and typing goes there. An area is extended from it. */
  readonly activeCell: Cell;
  /** The corner that the pointer and Shift move. */
  readonly corner: Cell;
  /** Where Tab began in this row; Enter goes back to this column. */
  readonly enterColumn: number | null;
}

/** Every change of a selection. */
export type Step = (selection: Selection, sheet: Sheet) => Selection;

export const stay: Step = (selection) => selection;

export function press(cell: Cell, whole: Whole): Step {
  return () => ({ ...oneCell(cell), areas: [areaBetween(cell, cell, whole)] });
}

/** With Ctrl, the other areas stay selected. */
export function pressMore(cell: Cell, whole: Whole): Step {
  return ({ areas }) => ({
    ...oneCell(cell),
    areas: [...areas, areaBetween(cell, cell, whole)],
  });
}

export function extendTo(cell: Cell): Step {
  return (selection) => ({
    ...withLastArea(selection, areaBetween(selection.activeCell, cell, lastArea(selection).whole)),
    corner: cell,
  });
}

export function extendBy(down: number, right: number): Step {
  return (selection, sheet) => {
    const { row, column } = selection.corner;
    const corner = onSheet({ row: row + down, column: column + right }, sheet);
    return extendTo(corner)(selection, sheet);
  };
}

export function arrow(down: number, right: number): Step {
  return ({ activeCell: { row, column } }, sheet) =>
    oneCell(onSheet({ row: row + down, column: column + right }, sheet));
}

/** To the next row, or to the next cell of what is selected. */
export function enter(direction: 1 | -1): Step {
  return (selection, sheet) => {
    const { activeCell, enterColumn } = selection;
    if (!isOneCell(selection)) return walk(selection, sheet, "columns", direction);

    const column = enterColumn ?? activeCell.column;
    return oneCell(onSheet({ row: activeCell.row + direction, column }, sheet));
  };
}

export function tab(direction: 1 | -1): Step {
  return (selection, sheet) => {
    const { activeCell, enterColumn } = selection;
    if (!isOneCell(selection)) return walk(selection, sheet, "rows", direction);

    const column = activeCell.column + direction;
    return {
      ...oneCell(onSheet({ row: activeCell.row, column }, sheet)),
      enterColumn: enterColumn ?? activeCell.column,
    };
  };
}

/** The whole lines of what is selected. Whole rows with their columns are the whole sheet. */
export function wholeLines(whole: "rows" | "columns"): Step {
  return (selection, sheet) => {
    const area = lastArea(selection);
    if (area.whole && area.whole !== whole) return everything(selection, sheet);
    return withLastArea(selection, { ...area, whole });
  };
}

export const everything: Step = ({ activeCell }, { rowCount, columnCount }) => {
  const corner = { row: rowCount - 1, column: columnCount - 1 };
  const all = areaBetween({ row: 0, column: 0 }, corner, "rows");
  return { areas: [all], activeCell, corner, enterColumn: null };
};

export function oneCell(cell: Cell): Selection {
  return {
    areas: [areaBetween(cell, cell, null)],
    activeCell: cell,
    corner: cell,
    enterColumn: null,
  };
}

export function isOneCell({ areas: [area, ...others] }: Selection): boolean {
  if (!area || others.length > 0 || area.whole) return false;
  return area.first.row === area.last.row && area.first.column === area.last.column;
}

/** With its whole lines up to the end of the sheet. */
export function withinSheet(area: Area, { rowCount, columnCount }: Sheet): Area {
  const { first, last, whole } = area;
  if (whole === "rows") {
    return {
      whole,
      first: { row: first.row, column: 0 },
      last: { row: last.row, column: columnCount - 1 },
    };
  }
  if (whole === "columns") {
    return {
      whole,
      first: { row: 0, column: first.column },
      last: { row: rowCount - 1, column: last.column },
    };
  }
  return area;
}

export function areaBetween(one: Cell, other: Cell, whole: Whole): Area {
  return {
    first: { row: Math.min(one.row, other.row), column: Math.min(one.column, other.column) },
    last: { row: Math.max(one.row, other.row), column: Math.max(one.column, other.column) },
    whole,
  };
}

/** Goes through all selected cells, down the columns or along the rows, and begins again. */
function walk(
  selection: Selection,
  sheet: Sheet,
  along: "rows" | "columns",
  direction: 1 | -1,
): Selection {
  const { activeCell } = selection;
  const areas = selection.areas.map((area) => withinSheet(area, sheet));
  const current = areas.findLastIndex((area) => contains(area, activeCell));
  const area = areas[current];
  if (!area) return selection;

  const next = placeIn(area, activeCell, along) + direction;
  if (next >= 0 && next < cellCount(area)) {
    return { ...selection, activeCell: cellAt(area, next, along) };
  }
  const other = areas.at((current + direction) % areas.length) ?? area;
  const place = direction === 1 ? 0 : cellCount(other) - 1;
  return { ...selection, activeCell: cellAt(other, place, along) };
}

function placeIn({ first, last }: Area, cell: Cell, along: "rows" | "columns"): number {
  const down = cell.row - first.row;
  const right = cell.column - first.column;
  return along === "rows"
    ? down * (last.column - first.column + 1) + right
    : right * (last.row - first.row + 1) + down;
}

function cellAt({ first, last }: Area, place: number, along: "rows" | "columns"): Cell {
  const length = along === "rows" ? last.column - first.column + 1 : last.row - first.row + 1;
  const line = Math.floor(place / length);
  const offset = place % length;
  return along === "rows"
    ? { row: first.row + line, column: first.column + offset }
    : { row: first.row + offset, column: first.column + line };
}

function cellCount({ first, last }: Area): number {
  return (last.row - first.row + 1) * (last.column - first.column + 1);
}

export function contains({ first, last }: Area, { row, column }: Cell): boolean {
  return row >= first.row && row <= last.row && column >= first.column && column <= last.column;
}

export function lastArea({ areas }: Selection): Area {
  // Never empty, by its type.
  return areas.at(-1) as Area;
}

function withLastArea(selection: Selection, area: Area): Selection {
  return { ...selection, areas: [...selection.areas.slice(0, -1), area], enterColumn: null };
}

function onSheet({ row, column }: Cell, { rowCount, columnCount }: Sheet): Cell {
  return {
    row: Math.min(Math.max(row, 0), rowCount - 1),
    column: Math.min(Math.max(column, 0), columnCount - 1),
  };
}
