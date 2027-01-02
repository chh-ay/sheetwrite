import type { Cell } from "#grid/state";
import type { Sheet } from "#workbook/sheet";
import type { Moment } from "#workbook/workbook";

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
  /** The active cell with all that is merged with it. */
  readonly activeBlock: Area;
  /**
   * Where a key came into a merged cell. Arrows, Enter and Tab go on in its row or column. After a
   * press it's the first cell, wherever one has pressed (recorded).
   */
  readonly cameTo: Cell;
  /** Where one went or extended last, so that it can be brought into sight. */
  readonly corner: Cell;
  /** Where Tab began in this row; Enter goes back to this column. */
  readonly enterColumn: number | null;
  /**
   * The moment of the picture in which its oldest part was chosen. What is done to the
   * cells goes by it, so only a selection that is made from nothing gets a new one.
   */
  readonly chosenAt: Moment;
}

export interface SheetWithMerges extends Sheet {
  readonly merges: readonly Area[];
  /** The block of filled cells around a cell. An empty cell has none and is alone. */
  currentRegion(cell: Cell): Area | null;
  /** The last filled cell before a gap in that direction, or the next filled one behind it. */
  dataEdge(cell: Cell, down: number, right: number): Cell;
  /** `null` while there is no engine to name it. */
  lastFilledCell(): Cell | null;
  /** The first cell that isn't frozen. */
  readonly firstScrolling: Cell;
  /** As many rows as scroll in sight. */
  readonly pageRows: number;
}

/** Every change of a selection. `shownAt` is the moment of the picture that one sees. */
export type Step = (selection: Selection, sheet: SheetWithMerges, shownAt: Moment) => Selection;

export const stay: Step = (selection) => selection;

export function press(cell: Cell, whole: Whole): Step {
  return (_selection, { merges }, shownAt) => {
    const pressed = pressedCell(cell, merges, shownAt);
    return whole ? { ...pressed, areas: [areaBetween(cell, cell, whole)] } : pressed;
  };
}

function pressedCell(cell: Cell, merges: readonly Area[], chosenAt: Moment): Selection {
  const pressed = oneCell(cell, merges, chosenAt);
  // What one presses is in sight already, so nothing scrolls. A key shows the first cell.
  return { ...pressed, cameTo: pressed.activeCell, corner: cell };
}

/** With Ctrl, the other areas stay selected. */
export function pressMore(cell: Cell, whole: Whole): Step {
  return ({ areas, chosenAt }, { merges }) => {
    const pressed = pressedCell(cell, merges, chosenAt);
    const area = whole ? areaBetween(cell, cell, whole) : pressed.activeBlock;
    return { ...pressed, areas: [...areas, area], activeArea: areas.length };
  };
}

/** Without `whole`, whole lines stay whole lines. */
export function extendTo(cell: Cell, whole?: Whole): Step {
  return (selection, { merges }) => {
    const lines = whole === undefined ? activeAreaOf(selection).whole : whole;
    const area = withWholeMerges(areaBetween(selection.activeCell, cell, lines), merges);
    return { ...withActiveArea(selection, area), corner: cell };
  };
}

/**
 * An arrow moves one edge, and only in its own direction, as in Excel (recorded, question 150).
 * The area takes merged cells whole, and gives one up in one step.
 */
export function extendBy(down: number, right: number): Step {
  return (selection, sheet) => {
    const { rowCount, columnCount, merges } = sheet;
    const { activeBlock } = selection;
    const before = withWholeLines(activeAreaOf(selection), sheet);
    const isAcross = before.whole === (down === 0 ? "columns" : "rows");
    const rowsOf = ({ first, last }: Area): Span => ({ first: first.row, last: last.row });
    const columnsOf = ({ first, last }: Area): Span => ({ first: first.column, last: last.column });
    const spanOf = down === 0 ? columnsOf : rowsOf;
    const [direction, count] = down === 0 ? [right, columnCount] : [down, rowCount];

    for (let distance = 1; ;) {
      const span = movedEdge(spanOf(before), spanOf(activeBlock), direction * distance, count);
      const [rows, columns] = down === 0 ? [rowsOf(before), span] : [span, columnsOf(before)];
      const old = spanOf(before);
      const isMoved = span.first !== old.first || span.last !== old.last;
      const moved: Area = {
        first: { row: rows.first, column: columns.first },
        last: { row: rows.last, column: columns.last },
        // A whole column gets an end when it loses its last cell.
        whole: isAcross || !isMoved ? before.whole : null,
      };
      const area = withWholeMerges(moved, merges);
      const isHeldByMerge = isSameArea(area, before) && !isSameArea(moved, before);
      if (!isHeldByMerge) {
        const corner = { row: activeBlock.first.row, column: activeBlock.first.column };
        if (down === 0) corner.column = span.edge;
        else corner.row = span.edge;
        return { ...withActiveArea(selection, area), corner };
      }

      // On to the far side of the merged cells that the edge would cut through.
      const held = merges.filter((merge) => isCutBy(moved, merge));
      const depths = held.map((merge) => {
        const { first, last } = spanOf(merge);
        return Math.min(last, span.last) - Math.max(first, span.first) + 1;
      });
      if (span.isAtBlock) return selection;
      distance += Math.max(...depths, 1);
    }
  };
}

interface Span {
  readonly first: number;
  readonly last: number;
}

/** The edge across from the active cell moves. Between the edges, the one in the key's way does. */
function movesLast({ first, last }: Span, block: Span, by: number): boolean {
  const isAtFirst = first === block.first;
  const isAtLast = last === block.last;
  return isAtFirst && isAtLast ? by > 0 : !isAtLast && (isAtFirst || by > 0);
}

function movedEdge(
  span: Span,
  block: Span,
  by: number,
  count: number,
): Span & { readonly edge: number; readonly isAtBlock: boolean } {
  const { first, last } = span;
  if (movesLast(span, block, by)) {
    const edge = Math.min(Math.max(last + by, block.last), count - 1);
    return { first, last: edge, edge, isAtBlock: edge === block.last };
  }
  const edge = Math.max(Math.min(first + by, block.first), 0);
  return { first: edge, last, edge, isAtBlock: edge === block.first };
}

export function arrow(down: number, right: number): Step {
  return (selection, sheet, shownAt) =>
    oneCell(nearestOnSheet(beside(selection, down, right), sheet), sheet.merges, shownAt);
}

/** Where a key goes that goes far. An area that gets extended goes from its far corner. */
export type Target = (from: Cell, sheet: SheetWithMerges, extended?: Selection) => Cell;

/** The data of the active cell's column or row counts, also for a wider area (recorded). */
export const dataEdge =
  (down: number, right: number): Target =>
  (from, sheet, extended) => {
    const { row, column } = extended ? farCell(extended, down, right) : from;
    const activeCell = extended?.activeCell ?? from;
    return down === 0
      ? { row, column: sheet.dataEdge({ row: activeCell.row, column }, down, right).column }
      : { row: sheet.dataEdge({ row, column: activeCell.column }, down, right).row, column };
  };

export const rowStart: Target = ({ row }, { firstScrolling }) => ({
  row,
  column: firstScrolling.column,
});

export const sheetStart: Target = (_from, { firstScrolling }) => firstScrolling;

/** Without an answer one stays where one is. */
export const lastFilled: Target = (from, sheet) => sheet.lastFilledCell() ?? from;

export const page =
  (direction: 1 | -1): Target =>
  (from, { pageRows }, extended) => {
    const { row, column } = extended ? farCell(extended, direction) : from;
    return { row: row + direction * pageRows, column };
  };

export function goTo(target: Target): Step {
  return ({ cameTo }, sheet, shownAt) =>
    oneCell(nearestOnSheet(target(cameTo, sheet), sheet), sheet.merges, shownAt);
}

export function extendToTarget(target: Target): Step {
  return (selection, sheet, shownAt) => {
    const cell = nearestOnSheet(target(farCell(selection), sheet, selection), sheet);
    return extendTo(cell)(selection, sheet, shownAt);
  };
}

/** The corner of the active area that moves with a key. */
function farCell(selection: Selection, down = 0, right = 0): Cell {
  const { first, last } = activeAreaOf(selection);
  const { activeBlock: block } = selection;
  const edge = (line: "row" | "column", by: number): number => {
    const span = { first: first[line], last: last[line] };
    const blockSpan = { first: block.first[line], last: block.last[line] };
    return movesLast(span, blockSpan, by || 1) ? span.last : span.first;
  };
  return { row: edge("row", down), column: edge("column", right) };
}

/** A merged cell is one step, and then it goes on where one came in. */
function beside({ activeBlock: { first, last }, cameTo }: Selection, down: number, right: number) {
  const from = (by: number, start: number, end: number, came: number): number =>
    by === 0 ? came : (by > 0 ? end : start) + by;
  return {
    row: from(down, first.row, last.row, cameTo.row),
    column: from(right, first.column, last.column, cameTo.column),
  };
}

/** To the next row, or to the next cell of what is selected. */
export function enter(direction: 1 | -1): Step {
  return (selection, sheet, shownAt) => {
    if (!isOneCell(selection)) return walk(selection, sheet, "columns", direction);

    const { row, column } = beside(selection, direction, 0);
    const next = { row, column: selection.enterColumn ?? column };
    return oneCell(nearestOnSheet(next, sheet), sheet.merges, shownAt);
  };
}

export function tab(direction: 1 | -1): Step {
  return (selection, sheet, shownAt) => {
    if (!isOneCell(selection)) return walk(selection, sheet, "rows", direction);

    const next = nearestOnSheet(beside(selection, 0, direction), sheet);
    return {
      ...oneCell(next, sheet.merges, shownAt),
      enterColumn: selection.enterColumn ?? selection.cameTo.column,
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

/**
 * The block of data around the active cell, and then the whole sheet; from an empty cell or from
 * whole lines the sheet at once. Of several areas, only the active one becomes the sheet. All as in
 * Excel (recorded).
 */
export const regionOrEverything: Step = (selection, sheet, chosenAt) => {
  if (selection.areas.length > 1) return withActiveArea(selection, wholeSheet(sheet));
  const known = sheet.currentRegion(selection.activeCell);
  // The whole sheet in its place would be too much for a Delete that comes next.
  if (!known) return selection;
  const region = withWholeMerges(known, sheet.merges);
  const isAlone = isSameArea(region, selection.activeBlock);
  const area = activeAreaOf(selection);
  if (isAlone || area.whole || isSameArea(region, area)) {
    return everything(selection, sheet, chosenAt);
  }
  const corner = selection.activeCell;
  return { ...selection, areas: [region], activeArea: 0, corner, enterColumn: null, chosenAt };
};

export const everything: Step = (selection, sheet, chosenAt) => {
  const areas = [wholeSheet(sheet)];
  return { ...selection, areas, activeArea: 0, enterColumn: null, chosenAt };
};

const wholeSheet = ({ rowCount, columnCount }: Sheet): Area =>
  areaBetween({ row: 0, column: 0 }, { row: rowCount - 1, column: columnCount - 1 }, "rows");

/** Or the merged cell that it belongs to. */
export function oneCell(cell: Cell, merges: readonly Area[], chosenAt: Moment): Selection {
  const active = activeAt(cell, merges);
  return {
    ...active,
    areas: [active.activeBlock],
    activeArea: 0,
    corner: active.activeCell,
    enterColumn: null,
    chosenAt,
  };
}

function activeAt(
  cell: Cell,
  merges: readonly Area[],
): Pick<Selection, "activeCell" | "activeBlock" | "cameTo"> {
  const block = merges.find((merge) => contains(merge, cell)) ?? areaBetween(cell, cell, null);
  return { activeCell: block.first, activeBlock: block, cameTo: cell };
}

export function isOneCell({ areas: [area, ...others], activeBlock }: Selection): boolean {
  return others.length === 0 && area !== undefined && isSameArea(area, activeBlock);
}

/** With all merged cells that it would cut through. Whole lines may cut them, as in Excel. */
function withWholeMerges(area: Area, merges: readonly Area[]): Area {
  if (area.whole) return area;

  let whole = merges.reduce(withWholeMerge, area);
  if (whole === area) return area;

  // Thousands can hold on to each other like bricks. In their order they are found in one pass.
  const byRow = merges.toSorted((one, other) => one.first.row - other.first.row);
  const byColumn = merges.toSorted((one, other) => one.first.column - other.first.column);
  for (;;) {
    const before = whole;
    for (const inOrder of [byRow, byColumn]) {
      whole = inOrder.reduce(withWholeMerge, whole);
      whole = inOrder.reduceRight(withWholeMerge, whole);
    }
    if (whole === before) return whole;
  }
}

function withWholeMerge(area: Area, merge: Area): Area {
  if (!isCutBy(area, merge)) return area;
  const { first, last } = area;
  return {
    first: {
      row: Math.min(first.row, merge.first.row),
      column: Math.min(first.column, merge.first.column),
    },
    last: {
      row: Math.max(last.row, merge.last.row),
      column: Math.max(last.column, merge.last.column),
    },
    whole: null,
  };
}

const isCutBy = (area: Area, merge: Area): boolean => meets(merge, area) && !isInside(merge, area);

/** Whether an area ends within merged cells. The first cell of one stands for all of it. */
export function cutsMerges(areas: readonly Area[], merges: readonly Area[]): boolean {
  return areas.some(
    (area) =>
      !area.whole &&
      merges.some((merge) => isCutBy(area, merge) && !isSameArea(area, cellArea(merge.first))),
  );
}

function meets(one: Area, other: Area): boolean {
  const isApartByRow = one.last.row < other.first.row || one.first.row > other.last.row;
  const isApartByColumn =
    one.last.column < other.first.column || one.first.column > other.last.column;
  return !isApartByRow && !isApartByColumn;
}

const isInside = (area: Area, other: Area): boolean =>
  contains(other, area.first) && contains(other, area.last);

const isSameArea = (one: Area, other: Area): boolean =>
  one.whole === other.whole && isInside(one, other) && isInside(other, one);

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
  sheet: SheetWithMerges,
  along: "rows" | "columns",
  direction: 1 | -1,
): Selection {
  const areas = selection.areas.map((area): Area => ({
    ...withWholeLines(area, sheet),
    whole: null,
  }));
  let mergeAt = (cell: Cell): Area | undefined => sheet.merges.find((one) => contains(one, cell));
  const nextCellOf = (index: number, start: Cell | null): Cell | null => {
    const parts = areas
      .slice(0, index)
      .reduce((left, earlier) => left.flatMap((part) => without(part, earlier)), [areas[index]!]);
    for (let after = start; ;) {
      const next = nextIn(parts, after, along, direction);
      const merge = next && mergeAt(next);
      if (!merge || isSameArea(cellArea(next), cellArea(merge.first))) return next;

      // A merged cell comes once, where its first cell is. Thousands may have to be passed.
      if (after === start) mergeAt = finderOf(sheet.merges);
      after = endOfMerge(merge, next, along, direction);
    }
  };

  const found = areas.findIndex((area) => contains(area, selection.activeCell));
  let activeArea = found === -1 ? selection.activeArea : found;
  let next = nextCellOf(activeArea, selection.activeCell);
  for (let count = 0; !next && count < areas.length; count++) {
    activeArea = (activeArea + direction + areas.length) % areas.length;
    next = nextCellOf(activeArea, null);
  }
  // Nothing but the covered part of merged cells is selected.
  if (!next) return selection;

  return { ...selection, ...activeAt(next, sheet.merges), activeArea, corner: next };
}

export const cellArea = (cell: Cell): Area => areaBetween(cell, cell, null);

/** The last covered cell of a merge in the line of `cell`, so that its first cell still comes. */
function endOfMerge(
  { first, last }: Area,
  { row, column }: Cell,
  along: "rows" | "columns",
  direction: 1 | -1,
): Cell {
  if (along === "rows") {
    const start = row === first.row ? first.column + 1 : first.column;
    return { row, column: direction === 1 ? last.column : start };
  }
  const start = column === first.column ? first.row + 1 : first.row;
  return { row: direction === 1 ? last.row : start, column };
}

const ROWS_IN_BAND = 64;

/** Finds the merged cell around a cell, for whoever asks many times. */
function finderOf(merges: readonly Area[]): (cell: Cell) => Area | undefined {
  const bands = new Map<number, Area[]>();
  const bandOf = (row: number): number => Math.floor(row / ROWS_IN_BAND);
  for (const merge of merges) {
    for (let band = bandOf(merge.first.row); band <= bandOf(merge.last.row); band++) {
      const inBand = bands.get(band);
      if (inBand) inBand.push(merge);
      else bands.set(band, [merge]);
    }
  }
  return (cell) => bands.get(bandOf(cell.row))?.find((merge) => contains(merge, cell));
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
