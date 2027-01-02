import { type Area, type Whole, withWholeLines } from "#grid/selection";
import type { Cell } from "#grid/state";
import type { Sheet } from "#workbook/sheet";

export interface Point {
  readonly x: number;
  readonly y: number;
}

/** What is pressed: a cell, or a header with all its line. */
export interface PressedSpot {
  readonly cell: Cell;
  readonly whole: Whole;
  readonly isCorner: boolean;
}

export interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** Of the whole grid, in CSS pixels. */
export interface Size {
  readonly width: number;
  readonly height: number;
  /** Device pixels for one CSS pixel. */
  readonly pixelRatio: number;
}

/** Lines that follow each other, counted from 0. */
export interface Lines {
  readonly first: number;
  readonly count: number;
}

export interface Frozen {
  readonly rows: number;
  readonly columns: number;
}

/** A part of the picture that scrolls as one: cells, row numbers, column titles or the corner. */
export interface Region {
  readonly box: Box;
  readonly holds: "cells" | "rowNumbers" | "columnTitles" | "corner";
  readonly scrollsRows: boolean;
  readonly scrollsColumns: boolean;
}

const ROW_HEIGHT = 21;
const COLUMN_WIDTH = 92;
const TITLE_HEIGHT = 24;
const NUMBER_WIDTH = 48;
const ROUNDING_ERROR = 1e-6;
const EDGE_ROWS_MAX = 15;

/** Which cells lie where. Scrolling changes in every frame, so it isn't in the grid's record. */
export class Viewport {
  scrollTop = 0;
  scrollLeft = 0;
  #sheet: Sheet = { id: "", name: "", rowCount: 0, columnCount: 0 };

  #size: Size;
  /** Waits for the next frame. Until then, presses go by what one sees. */
  #asked = { right: 0, down: 0 };

  constructor(
    size: Size,
    readonly frozen: Frozen,
  ) {
    this.#size = size;
  }

  get size(): Size {
    return this.#size;
  }

  get width(): number {
    return this.#size.width;
  }

  get height(): number {
    return this.#size.height;
  }

  get pixelRatio(): number {
    return this.#size.pixelRatio;
  }

  /** The first cell in sight stays, unless the sheet ends before the new edge. */
  resize(size: Size): void {
    this.#size = size;
    this.scrollBy(0, 0);
  }

  /** From its first cell on. */
  showSheet(sheet: Sheet): void {
    this.#sheet = sheet;
    this.scrollTop = 0;
    this.scrollLeft = 0;
    this.#asked = { right: 0, down: 0 };
  }

  /** The shown sheet may have got more or fewer rows. One stays where one is. */
  updateSheet(sheet: Sheet): void {
    this.#sheet = sheet;
  }

  withWholeLines(area: Area): Area {
    return withWholeLines(area, this.#sheet);
  }

  askToScroll(right: number, down: number): void {
    this.#asked = { right: this.#asked.right + right, down: this.#asked.down + down };
  }

  /** The active cell goes as far, so it keeps its place on the screen, as in Excel (recorded). */
  askForPages(count: number): void {
    this.askToScroll(0, count * this.pageRows * ROW_HEIGHT);
  }

  scrollAsAsked(): void {
    this.scrollBy(this.#asked.right, this.#asked.down);
    this.#asked = { right: 0, down: 0 };
  }

  /**
   * Stays on whole device pixels, so that a picture can be moved without drawing it again. Tells
   * whether there was something left to scroll.
   */
  scrollBy(right: number, down: number): boolean {
    const { scrollLeft, scrollTop } = this;
    const most = {
      left: NUMBER_WIDTH + this.#sheet.columnCount * COLUMN_WIDTH - this.width,
      top: TITLE_HEIGHT + this.#sheet.rowCount * ROW_HEIGHT - this.height,
    };
    // A sheet smaller than the grid has less than nothing to scroll.
    const left = Math.max(Math.min(this.scrollLeft + right, most.left), 0);
    const top = Math.max(Math.min(this.scrollTop + down, most.top), 0);
    this.scrollLeft = this.pixels(left) / this.pixelRatio;
    this.scrollTop = this.pixels(top) / this.pixelRatio;
    return this.scrollLeft !== scrollLeft || this.scrollTop !== scrollTop;
  }

  reveal(cell: Cell): void {
    const { x, y, width, height } = this.boxOf(cell);
    const { x: left, y: top } = this.#frozenEnd;
    const right =
      cell.column < this.frozen.columns
        ? 0
        : Math.min(x - left, 0) || Math.max(x + width - this.width, 0);
    const down =
      cell.row < this.frozen.rows
        ? 0
        : Math.min(y - top, 0) || Math.max(y + height - this.height, 0);
    this.scrollBy(right, down);
  }

  get firstScrolling(): Cell {
    return { row: this.frozen.rows, column: this.frozen.columns };
  }

  /** As many rows as scroll in sight. */
  get pageRows(): number {
    return Math.max(Math.floor((this.height - this.#frozenEnd.y) / ROW_HEIGHT), 1);
  }

  /** Where the cells begin that scroll. */
  get #frozenEnd(): Point {
    return {
      x: NUMBER_WIDTH + this.frozen.columns * COLUMN_WIDTH,
      y: TITLE_HEIGHT + this.frozen.rows * ROW_HEIGHT,
    };
  }

  regions(): Region[] {
    const { x: frozenRight, y: frozenBottom } = this.#frozenEnd;
    const across = [
      { from: 0, to: NUMBER_WIDTH, isHeader: true, scrolls: false },
      { from: NUMBER_WIDTH, to: frozenRight, isHeader: false, scrolls: false },
      { from: frozenRight, to: this.width, isHeader: false, scrolls: true },
    ];
    const downward = [
      { from: 0, to: TITLE_HEIGHT, isHeader: true, scrolls: false },
      { from: TITLE_HEIGHT, to: frozenBottom, isHeader: false, scrolls: false },
      { from: frozenBottom, to: this.height, isHeader: false, scrolls: true },
    ];

    return downward.flatMap((rows) =>
      across
        .filter((columns) => columns.to > columns.from && rows.to > rows.from)
        .map((columns): Region => {
          const box = {
            x: columns.from,
            y: rows.from,
            width: columns.to - columns.from,
            height: rows.to - rows.from,
          };
          const titles = columns.isHeader ? "corner" : "columnTitles";
          const cells = columns.isHeader ? "rowNumbers" : "cells";
          return {
            box,
            holds: rows.isHeader ? titles : cells,
            scrollsRows: rows.scrolls,
            scrollsColumns: columns.scrolls,
          };
        }),
    );
  }

  boxOf({ row, column }: Cell): Box {
    return {
      x:
        NUMBER_WIDTH + column * COLUMN_WIDTH - (column < this.frozen.columns ? 0 : this.scrollLeft),
      y: TITLE_HEIGHT + row * ROW_HEIGHT - (row < this.frozen.rows ? 0 : this.scrollTop),
      width: COLUMN_WIDTH,
      height: ROW_HEIGHT,
    };
  }

  /** Of a merged cell, from its first to its last one. Its frozen part always stays in sight. */
  boxOfBlock({ first, last }: Area): Box {
    const { x, y } = this.boxOf(first);
    const end = this.boxOf(last);
    const { rows, columns } = this.frozen;
    const { x: frozenRight, y: frozenBottom } = this.#frozenEnd;
    const isCutDown = first.column < columns && last.column >= columns;
    const isCutAcross = first.row < rows && last.row >= rows;
    const right = Math.max(end.x + end.width, isCutDown ? frozenRight : 0);
    const bottom = Math.max(end.y + end.height, isCutAcross ? frozenBottom : 0);
    return { x, y, width: right - x, height: bottom - y };
  }

  /** Where an area lies in a pane, also as far as it isn't in sight there. */
  boxIn({ scrollsRows, scrollsColumns }: Region, { first, last }: Area): Box {
    return {
      x: NUMBER_WIDTH + first.column * COLUMN_WIDTH - (scrollsColumns ? this.scrollLeft : 0),
      y: TITLE_HEIGHT + first.row * ROW_HEIGHT - (scrollsRows ? this.scrollTop : 0),
      width: (last.column - first.column + 1) * COLUMN_WIDTH,
      height: (last.row - first.row + 1) * ROW_HEIGHT,
    };
  }

  /** Also the row below the box, when its upper border lies on the last pixel of the box. */
  rowsIn({ y, height }: Box, scrolls: boolean): Lines {
    const { rowCount } = this.#sheet;
    const start = y - TITLE_HEIGHT + (scrolls ? this.scrollTop : 0);
    const most = scrolls ? rowCount : Math.min(this.frozen.rows, rowCount);
    return linesBetween(start, start + height + 1, ROW_HEIGHT, most);
  }

  columnsIn({ x, width }: Box, scrolls: boolean): Lines {
    const { columnCount } = this.#sheet;
    const start = x - NUMBER_WIDTH + (scrolls ? this.scrollLeft : 0);
    const most = scrolls ? columnCount : Math.min(this.frozen.columns, columnCount);
    return linesBetween(start, start + width + 1, COLUMN_WIDTH, most);
  }

  /** `null` beyond the last cell. */
  spotAt({ x, y }: Point): PressedSpot | null {
    const isRowNumber = x < NUMBER_WIDTH;
    const isColumnTitle = y < TITLE_HEIGHT;
    const { row, column } = this.#cellUnder({ x, y });
    if (row >= this.#sheet.rowCount || column >= this.#sheet.columnCount) return null;

    const isCorner = isRowNumber && isColumnTitle;
    const line = isRowNumber ? "rows" : "columns";
    const inSight = this.#firstInSight;
    return {
      cell: {
        row: isColumnTitle ? inSight.row : row,
        column: isRowNumber ? inSight.column : column,
      },
      whole: isRowNumber || isColumnTitle ? line : null,
      isCorner,
    };
  }

  /** The first that isn't cut off. In a pressed line, typing goes there, as in Excel. */
  get #firstInSight(): Cell {
    return {
      row: this.frozen.rows > 0 ? 0 : Math.ceil(this.scrollTop / ROW_HEIGHT),
      column: this.frozen.columns > 0 ? 0 : Math.ceil(this.scrollLeft / COLUMN_WIDTH),
    };
  }

  /** The cell in sight that is nearest to the pointer, wherever it is. */
  cellNear({ x, y }: Point): Cell {
    const { row, column } = this.#cellUnder({
      x: Math.min(Math.max(x, NUMBER_WIDTH), this.width - 1),
      y: Math.min(Math.max(y, TITLE_HEIGHT), this.height - 1),
    });
    return {
      row: Math.min(row, this.#sheet.rowCount - 1),
      column: Math.min(column, this.#sheet.columnCount - 1),
    };
  }

  /** How far to scroll in one frame while the pointer is held over the edge. */
  beyondEdge({ x, y }: Point): Point {
    const beyond = (at: number, first: number, last: number, most: number): number =>
      Math.min(Math.max(at - last, 0), most) + Math.max(Math.min(at - first, 0), -most);
    return {
      x: beyond(x, NUMBER_WIDTH, this.width, COLUMN_WIDTH),
      y: beyond(y, TITLE_HEIGHT, this.height, EDGE_ROWS_MAX * ROW_HEIGHT),
    };
  }

  #cellUnder({ x, y }: Point): Cell {
    return {
      row: lineAt(y - TITLE_HEIGHT, ROW_HEIGHT, this.frozen.rows, this.scrollTop),
      column: lineAt(x - NUMBER_WIDTH, COLUMN_WIDTH, this.frozen.columns, this.scrollLeft),
    };
  }

  isInSight(cell: Cell): boolean {
    const pane = this.paneOf(cell);
    const { x, y, width, height } = this.boxOf(cell);
    if (!pane || x + width <= pane.x || y + height <= pane.y) return false;
    return x < pane.x + pane.width && y < pane.y + pane.height;
  }

  /** The pane in which a cell is seen. */
  paneOf({ row, column }: Cell): Box | undefined {
    return this.regions().find(
      ({ holds, scrollsRows, scrollsColumns }) =>
        holds === "cells" &&
        scrollsRows === row >= this.frozen.rows &&
        scrollsColumns === column >= this.frozen.columns,
    )?.box;
  }

  /**
   * A length in whole device pixels. Half a pixel always goes up, although scrolled lengths
   * aren't exact: a line has to land on the same pixel wherever the picture was moved to.
   */
  pixels(length: number): number {
    return Math.floor(length * this.pixelRatio + 0.5 + ROUNDING_ERROR);
  }

  pixelBox({ x, y, width, height }: Box): Box {
    const left = this.pixels(x);
    const top = this.pixels(y);
    return {
      x: left,
      y: top,
      width: this.pixels(x + width) - left,
      height: this.pixels(y + height) - top,
    };
  }
}

function lineAt(offset: number, size: number, frozenCount: number, scrolled: number): number {
  return Math.floor((offset < frozenCount * size ? offset : offset + scrolled) / size);
}

function linesBetween(start: number, end: number, size: number, most: number): Lines {
  const first = Math.min(Math.floor(start / size), most);
  return { first, count: Math.min(Math.ceil(end / size), most) - first };
}
