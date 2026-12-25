/** The workbook behind one picture of the canvas, on the real engine. */
import { createGrid, type DocumentOp, type Grid } from "@sheetwrite/core";

import type { Piece, PieceCell } from "./canvas-piece.js";
import type { Picture } from "./canvas-view.js";
import { cellAt, clamp, entry } from "./page-sheet.js";

export const CANVAS_SHEET = "canvas";
const EXTRA_ROWS = 130;
/** Columns beside the picture, for what its rows need. */
const EXTRA_COLUMNS = 7;
const COLUMN_PX = 60;
/** Few enough that writing them never holds up a frame for long. */
const PATCHES_AT_ONCE = 600;
/** A sheet that the reader waits for gets this much of the time between two frames. */
const OPENING_MS = 24;
/** The first sheet is made while the browser has nothing else to do, or after this wait. */
const IDLE_WAIT_MS = 60;
const NO_IDLE_WAIT_MS = 4;

export interface CanvasSheet {
  readonly piece: Piece;
  readonly grid: Grid;
  readonly picture: Picture;
  /** The picture's columns, for reading its values. */
  readonly columns: readonly number[];
  /** Whether all of its functions have loaded. */
  isCalculated: boolean;
}

export const wait = (milliseconds: number): Promise<void> =>
  new Promise((resolve) => setTimeout(resolve, milliseconds));

/** Safari has no idle callbacks. */
const idle = (): Promise<void> =>
  typeof requestIdleCallback === "function"
    ? new Promise((resolve) => requestIdleCallback(() => resolve(), { timeout: IDLE_WAIT_MS }))
    : wait(NO_IDLE_WAIT_MS);

/** A text that starts with `'` stays a text, as in any cell. */
function cell_operation([row, col, content]: PieceCell): DocumentOp {
  if (typeof content === "string" && content.startsWith("'")) {
    return {
      op: "set",
      addr: cellAt(CANVAS_SHEET, row, col),
      value: { kind: "literal", value: content.slice(1) },
    };
  }
  return entry(CANVAS_SHEET, row, col, content);
}

export function writeCells(grid: Grid, cells: readonly PieceCell[]): void {
  grid.applyRemoteOperations(cells.map(cell_operation));
}

function create_grid(holder: HTMLElement, name: string, { cols, rows }: Picture): Promise<Grid> {
  return createGrid(holder, {
    workbook: {
      activeSheet: CANVAS_SHEET,
      sheets: [
        {
          id: CANVAS_SHEET,
          name,
          rowCount: rows * 3 + EXTRA_ROWS,
          columns: Array.from({ length: cols + EXTRA_COLUMNS }, (_, col) => ({
            key: `c${col}`,
            header: "",
            width: COLUMN_PX,
          })),
        },
      ],
    },
  });
}

export interface BuildSheetOptions {
  readonly piece: Piece;
  readonly picture: Picture;
  /** The hidden element that holds the grids. */
  readonly engine: HTMLElement;
  /** Whether a picture already shows, so that frames must go on. */
  readonly isShowing: () => boolean;
}

/** Makes a piece's sheet, little by little. */
export async function buildSheet({
  piece,
  picture,
  engine,
  isShowing: is_showing,
}: BuildSheetOptions): Promise<CanvasSheet> {
  const holder = document.createElement("div");
  engine.append(holder);
  const grid = await create_grid(holder, piece.name, picture);
  const cells = piece.build(picture.cols, picture.rows);
  let until = 0;
  for (let from = 0; from < cells.length; from += PATCHES_AT_ONCE) {
    if (!is_showing()) await idle();
    else if (performance.now() > until) {
      await new Promise(requestAnimationFrame);
      until = performance.now() + OPENING_MS;
    }
    writeCells(grid, cells.slice(from, from + PATCHES_AT_ONCE));
  }
  const columns = Array.from({ length: picture.cols }, (_, col) => col);
  return { piece, grid, picture, columns, isCalculated: false };
}

/** Reads the values into the sheet's picture; says whether every cell has a number. */
export function readValues({ grid, picture, columns }: CanvasSheet): boolean {
  const rows = { start: 0, end: picture.rows };
  const { values } = grid.store.getVisibleWindow(CANVAS_SHEET, rows, columns);
  let is_calculated = true;
  for (let index = 0; index < picture.count; index++) {
    const value = values[index];
    const is_number = typeof value === "number" && Number.isFinite(value);
    if (!is_number) is_calculated = false;
    picture.values[index] = is_number ? clamp(value, 0, 100) : 0;
  }
  return is_calculated;
}
