import type { Cell } from "#grid/state";
import type { Sheet } from "#workbook/sheet";

export interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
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

/** Which cells lie where. Scrolling changes in every frame, so it isn't in the grid's record. */
export class Viewport {
  scrollTop = 0;
  scrollLeft = 0;
  #rowCount = 0;
  #columnCount = 0;

  constructor(
    readonly width: number,
    readonly height: number,
    /** Device pixels for one CSS pixel. */
    readonly pixelRatio: number,
    readonly frozen: Frozen,
  ) {}

  /** From its first cell on. */
  showSheet({ rowCount, columnCount }: Sheet): void {
    this.#rowCount = rowCount;
    this.#columnCount = columnCount;
    this.scrollTop = 0;
    this.scrollLeft = 0;
  }

  /** Stays on whole device pixels, so that a picture can be moved without drawing it again. */
  scrollBy(right: number, down: number): void {
    const most = {
      left: NUMBER_WIDTH + this.#columnCount * COLUMN_WIDTH - this.width,
      top: TITLE_HEIGHT + this.#rowCount * ROW_HEIGHT - this.height,
    };
    // A sheet smaller than the grid has less than nothing to scroll.
    const left = Math.max(Math.min(this.scrollLeft + right, most.left), 0);
    const top = Math.max(Math.min(this.scrollTop + down, most.top), 0);
    this.scrollLeft = this.pixels(left) / this.pixelRatio;
    this.scrollTop = this.pixels(top) / this.pixelRatio;
  }

  reveal(cell: Cell): void {
    const { x, y, width, height } = this.boxOf(cell);
    const left = NUMBER_WIDTH + this.frozen.columns * COLUMN_WIDTH;
    const top = TITLE_HEIGHT + this.frozen.rows * ROW_HEIGHT;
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

  regions(): Region[] {
    const frozenRight = NUMBER_WIDTH + this.frozen.columns * COLUMN_WIDTH;
    const frozenBottom = TITLE_HEIGHT + this.frozen.rows * ROW_HEIGHT;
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

  rowsIn({ y, height }: Box, scrolls: boolean): Lines {
    const start = y - TITLE_HEIGHT + (scrolls ? this.scrollTop : 0);
    return linesBetween(start, start + height, ROW_HEIGHT, this.#rowCount);
  }

  columnsIn({ x, width }: Box, scrolls: boolean): Lines {
    const start = x - NUMBER_WIDTH + (scrolls ? this.scrollLeft : 0);
    return linesBetween(start, start + width, COLUMN_WIDTH, this.#columnCount);
  }

  /** `null` on a header. */
  cellAt(x: number, y: number): Cell | null {
    if (x < NUMBER_WIDTH || y < TITLE_HEIGHT || x >= this.width || y >= this.height) return null;

    const column = lineAt(x - NUMBER_WIDTH, COLUMN_WIDTH, this.frozen.columns, this.scrollLeft);
    const row = lineAt(y - TITLE_HEIGHT, ROW_HEIGHT, this.frozen.rows, this.scrollTop);
    return row < this.#rowCount && column < this.#columnCount ? { row, column } : null;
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
