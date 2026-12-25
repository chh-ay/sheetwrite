/**
 * What a sheet of the canvas is. Each point of its picture is a cell whose
 * formula gives a value from 0 to 100; a piece says what those formulas are,
 * which colors the values have, and how the reader moves them.
 */
import { columnLetters } from "./page-sheet.js";

/** Colors for the values 0 to 100, three numbers for each. */
export const COLOR_COUNT = 101;
export const COLOR_PARTS = 3;

/** A star in about six of a thousand cells, always the same ones. */
export const STAR = "MOD(SIN(ROW()*12.9898+COLUMN()*78.233)*43758.5453,1)>0.994";

/** Row and column from 0, and the content: a formula after `=`, a text after `'`. */
export type PieceCell = readonly [row: number, col: number, content: string | number];

/** What the picture does next: its control moves, or cells change. */
export type PieceChange = { readonly control: number } | { readonly cells: readonly PieceCell[] };

export interface Point {
  readonly col: number;
  readonly row: number;
}

/** A place in the picture as parts of its width and height. */
export interface PictureSpot {
  readonly x: number;
  readonly y: number;
}

export interface PieceDrag extends Point {
  /** Columns from where the pointer went down. */
  readonly moved: number;
  /** Columns since the last call. */
  readonly step: number;
  /** The control's value when the pointer went down. */
  readonly control: number;
  /** Whether the pointer is a good way from the last place where this was true. */
  readonly far: boolean;
}

export interface NumberControl {
  readonly label: string;
  readonly min: number;
  readonly max: number;
  readonly step: number;
  value: number;
}

export interface TextControl {
  readonly label: string;
  readonly longest: number;
  value: string;
}

interface PieceBase {
  readonly name: string;
  readonly cursor: string;
  /** What the picture shows now, for a reader who does not see it. */
  about(): string;
  /** Where the numbers differ most. */
  focus(): PictureSpot;
  /** All cells of the sheet; the picture stands in the first `rows` rows and `cols` columns. */
  build(cols: number, rows: number): PieceCell[];
  colors(valueAt: (row: number, col: number) => unknown): Float32Array;
  press?(at: Point): readonly PieceCell[];
  drag(drag: PieceDrag): PieceChange;
  /** One step of what moves by itself; `values` are those of the picture's cells. */
  tick(seconds: number, values: Float32Array): PieceChange;
  /** Hears of each cell that was written. */
  wrote?(row: number, col: number, content: string | number): void;
}

export interface NumberPiece extends PieceBase {
  readonly kind: "number";
  readonly control: NumberControl;
  /** The cells to write for a new value of the control. */
  set(value: number, isByReader: boolean): readonly PieceCell[];
  /** The control's value that fits the page's theme, or null once the reader chose one. */
  themeValue?(): number | null;
}

export interface TextPiece extends PieceBase {
  readonly kind: "text";
  readonly control: TextControl;
  set(text: string): readonly PieceCell[];
}

export type Piece = NumberPiece | TextPiece;

export const cellName = (row: number, col: number): string => `${columnLetters(col)}${row + 1}`;
export const fixedName = (row: number, col = 0): string => `$${columnLetters(col)}$${row + 1}`;

export type ColorStop = readonly [value: number, red: number, green: number, blue: number];

/** The colors between stops, which go up from the value 0 to 100. */
export function colorScale(stops: readonly ColorStop[]): Float32Array {
  const colors = new Float32Array(COLOR_COUNT * COLOR_PARTS);
  let from: ColorStop | undefined;
  for (const to of stops) {
    if (from !== undefined) {
      for (let value = from[0]; value <= to[0]; value++) {
        const part = (value - from[0]) / (to[0] - from[0]);
        for (const channel of [1, 2, 3] as const) {
          colors[value * COLOR_PARTS + channel - 1] =
            from[channel] + (to[channel] - from[channel]) * part;
        }
      }
    }
    from = to;
  }
  return colors;
}

/** Adds every cell of the picture to `cells`. */
export function addPicture(
  cells: PieceCell[],
  cols: number,
  rows: number,
  formula: (row: number, col: number) => string,
): void {
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) cells.push([row, col, formula(row, col)]);
  }
}
