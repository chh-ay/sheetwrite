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
  /** At least one. They may overlap. */
  readonly areas: readonly Area[];
  /** The place in `areas` of the one that holds the active cell and is extended. */
  readonly activeArea: number;
  /** Typing goes there, and the active area is extended from it. */
  readonly activeCell: Cell;
  /** Where the area was extended last, so that it can be brought into sight. */
  readonly corner: Cell;
  /** Where Tab began in this row; Enter goes back to this column. */
  readonly enterColumn: number | null;
  /**
   * The workbook's revision in the picture where its oldest part was chosen. What is done to the
   * cells goes by it, so only a selection that is made from nothing gets a new one.
   */
  readonly chosenAt: number;
}

/** Every change of a selection. `shownAt` is the revision of the picture that one sees. */
export type Step = (selection: Selection, sheet: Sheet, shownAt: number) => Selection;

export const stay: Step = (selection) => selection;

export function press(cell: Cell, whole: Whole): Step {
  return (_selection, _sheet, shownAt) => ({
    ...oneCell(cell, shownAt),
    areas: [areaBetween(cell, cell, whole)],
  });
}

/** With Ctrl, the other areas stay selected. */
export function pressMore(cell: Cell, whole: Whole): Step {
  return ({ areas, chosenAt }) => ({
    ...oneCell(cell, chosenAt),
    areas: [...areas, areaBetween(cell, cell, whole)],
    activeArea: areas.length,
  });
}

/** Without `whole`, whole lines stay whole lines. */
export function extendTo(cell: Cell, whole?: Whole): Step {
  return (selection) => {
    const lines = whole === undefined ? activeAreaOf(selection).whole : whole;
    const area = areaBetween(selection.activeCell, cell, lines);
    return { ...withActiveArea(selection, area), corner: cell };
  };
}

/** An arrow moves one edge, and only in its own direction, as in Excel (recorded, question 150). */
export function extendBy(down: number, right: number): Step {
  return (selection, { rowCount, columnCount }) => {
    const { activeCell } = selection;
    const { first, last, whole } = activeAreaOf(selection);
    const rows = movedEdge(first.row, last.row, activeCell.row, down, rowCount);
    const columns = movedEdge(first.column, last.column, activeCell.column, right, columnCount);
    const area = {
      first: { row: rows.first, column: columns.first },
      last: { row: rows.last, column: columns.last },
      whole,
    };
    const corner = { row: rows.moved, column: columns.moved };
    return { ...withActiveArea(selection, area), corner };
  };
}

/** The edge across from the active cell moves. Between the edges, the one in the arrow's way does. */
function movedEdge(first: number, last: number, active: number, by: number, count: number) {
  if (by === 0) return { first, last, moved: active };

  const isLast =
    active === first && active === last ? by > 0 : active !== last && (active === first || by > 0);
  const moved = Math.min(Math.max((isLast ? last : first) + by, 0), count - 1);
  return isLast ? { first, last: moved, moved } : { first: moved, last, moved };
}

export function arrow(down: number, right: number): Step {
  return ({ activeCell: { row, column } }, sheet, shownAt) =>
    oneCell(nearestOnSheet({ row: row + down, column: column + right }, sheet), shownAt);
}

/** To the next row, or to the next cell of what is selected. */
export function enter(direction: 1 | -1): Step {
  return (selection, sheet, shownAt) => {
    const { activeCell, enterColumn } = selection;
    if (!isOneCell(selection)) return walk(selection, sheet, "columns", direction);

    const column = enterColumn ?? activeCell.column;
    return oneCell(nearestOnSheet({ row: activeCell.row + direction, column }, sheet), shownAt);
  };
}

export function tab(direction: 1 | -1): Step {
  return (selection, sheet, shownAt) => {
    const { activeCell, enterColumn } = selection;
    if (!isOneCell(selection)) return walk(selection, sheet, "rows", direction);

    const column = activeCell.column + direction;
    return {
      ...oneCell(nearestOnSheet({ row: activeCell.row, column }, sheet), shownAt),
      enterColumn: enterColumn ?? activeCell.column,
    };
  };
}

/** The whole lines of what is selected. Whole rows with their columns are the whole sheet. */
export function wholeLines(whole: "rows" | "columns"): Step {
  return (selection, sheet, shownAt) => {
    const area = activeAreaOf(selection);
    if (area.whole && area.whole !== whole) return everything(selection, sheet, shownAt);
    return withActiveArea(selection, { ...area, whole });
  };
}

export const everything: Step = ({ activeCell }, { rowCount, columnCount }, chosenAt) => {
  const corner = { row: rowCount - 1, column: columnCount - 1 };
  const all = areaBetween({ row: 0, column: 0 }, corner, "rows");
  return { areas: [all], activeArea: 0, activeCell, corner, enterColumn: null, chosenAt };
};

export function oneCell(cell: Cell, chosenAt: number): Selection {
  return {
    areas: [areaBetween(cell, cell, null)],
    activeArea: 0,
    activeCell: cell,
    corner: cell,
    enterColumn: null,
    chosenAt,
  };
}

export function isOneCell({ areas: [area, ...others] }: Selection): boolean {
  if (!area || others.length > 0 || area.whole) return false;
  return area.first.row === area.last.row && area.first.column === area.last.column;
}

/** With its whole lines up to the end of the sheet. */
export function withWholeLines(area: Area, { rowCount, columnCount }: Sheet): Area {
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

/**
 * Goes through all selected cells, down the columns or along the rows, and begins again. A cell
 * in several areas belongs to the first of them, so that nobody types into it twice.
 */
function walk(
  selection: Selection,
  sheet: Sheet,
  along: "rows" | "columns",
  direction: 1 | -1,
): Selection {
  const areas = selection.areas.map((area): Area => ({
    ...withWholeLines(area, sheet),
    whole: null,
  }));
  const ownCells = (index: number): Area[] =>
    areas
      .slice(0, index)
      .reduce((left, earlier) => left.flatMap((part) => without(part, earlier)), [areas[index]!]);

  let activeArea = areas.findIndex((area) => contains(area, selection.activeCell));
  let activeCell = nextIn(ownCells(activeArea), selection.activeCell, along, direction);
  // The first area has all its cells to itself, so this ends there at the latest.
  while (!activeCell) {
    activeArea = (activeArea + direction + areas.length) % areas.length;
    activeCell = nextIn(ownCells(activeArea), null, along, direction);
  }

  return { ...selection, activeArea, activeCell };
}

/** The cell after `cell`, or the first one of all; `null` when there is none left. */
function nextIn(
  parts: readonly Area[],
  cell: Cell | null,
  along: "rows" | "columns",
  direction: 1 | -1,
): Cell | null {
  // Turned so that it always goes forward through `line`, and then to the next one.
  const turned = ({ row, column }: Cell): { line: number; place: number } =>
    along === "rows"
      ? { line: row * direction, place: column * direction }
      : { line: column * direction, place: row * direction };
  const after = cell && turned(cell);

  const nexts = parts.flatMap(({ first, last }) => {
    const [from, to] =
      direction === 1 ? [turned(first), turned(last)] : [turned(last), turned(first)];
    if (!after || after.line < from.line) return [from];
    if (after.line > to.line) return [];
    if (after.place < to.place) {
      return [{ line: after.line, place: Math.max(after.place + 1, from.place) }];
    }
    return after.line < to.line ? [{ line: after.line + 1, place: from.place }] : [];
  });
  const [next] = nexts.toSorted((one, other) => one.line - other.line || one.place - other.place);
  if (!next) return null;

  const [line, place] = [next.line * direction, next.place * direction];
  return along === "rows" ? { row: line, column: place } : { row: place, column: line };
}

export function contains({ first, last }: Area, { row, column }: Cell): boolean {
  return row >= first.row && row <= last.row && column >= first.column && column <= last.column;
}

/** Beyond every sheet, for the ends of whole lines. */
const BEYOND = 2 ** 31;

/**
 * Areas with the same cells, each of them only once, and `start` first if it's given. Whole lines
 * stay whole lines, so rows and columns may cross.
 */
export function withoutOverlaps(areas: readonly Area[], start?: Cell): Area[] {
  const first = start ? [areaBetween(start, start, null)] : [];
  const kept: Area[] = [];
  for (const area of areas.toSorted((one, other) => Number(!one.whole) - Number(!other.whole))) {
    const others = area.whole ? kept : [...first, ...kept];
    kept.push(
      ...others.reduce((left, other) => left.flatMap((part) => without(part, other)), [area]),
    );
  }
  return [...first, ...kept];
}

/** What is left of an area beside another one: at most a part on each side. */
function without(area: Area, other: Area): Area[] {
  if (area.whole && area.whole !== other.whole) return [area];

  const { first, last } = withEnds(area);
  const taken = withEnds(other);
  const top = Math.max(first.row, taken.first.row);
  const bottom = Math.min(last.row, taken.last.row);
  const left = Math.max(first.column, taken.first.column);
  const right = Math.min(last.column, taken.last.column);
  if (top > bottom || left > right) return [area];

  return [
    { first, last: { row: top - 1, column: last.column } },
    { first: { row: bottom + 1, column: first.column }, last },
    { first: { row: top, column: first.column }, last: { row: bottom, column: left - 1 } },
    { first: { row: top, column: right + 1 }, last: { row: bottom, column: last.column } },
  ]
    .filter((part) => part.first.row <= part.last.row && part.first.column <= part.last.column)
    .map((part) => ({ ...part, whole: area.whole }));
}

function withEnds({ first, last, whole }: Area): Pick<Area, "first" | "last"> {
  if (whole === "rows") {
    return { first: { ...first, column: 0 }, last: { ...last, column: BEYOND } };
  }
  if (whole === "columns") return { first: { ...first, row: 0 }, last: { ...last, row: BEYOND } };
  return { first, last };
}

export function activeAreaOf({ areas, activeArea }: Selection): Area {
  return areas[activeArea]!;
}

function withActiveArea(selection: Selection, area: Area): Selection {
  const areas = selection.areas.with(selection.activeArea, area);
  return { ...selection, areas, enterColumn: null };
}

function nearestOnSheet({ row, column }: Cell, { rowCount, columnCount }: Sheet): Cell {
  return {
    row: Math.min(Math.max(row, 0), rowCount - 1),
    column: Math.min(Math.max(column, 0), columnCount - 1),
  };
}
