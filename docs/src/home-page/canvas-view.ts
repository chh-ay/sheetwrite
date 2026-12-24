/**
 * Paints the canvas: near by a sheet with numbers, letters and row numbers,
 * and from far away a whole picture. The engine calculated every point; this
 * module only paints the values.
 */
import { COLOR_PARTS, type Piece, type Point } from "./canvas-piece.js";
import { colorsOf, clamp, columnLetters } from "./page-sheet.js";

const FIRST_CELL = { width: 96, height: 32 } as const;
const SMALLEST_TEXT_CELL = 30;
/** A window narrower than this has smaller points and a narrower gutter. */
const NARROW_PX = 700;
const POINT_PX = 8;
const NARROW_POINT_PX = 6;
const MOST_COLUMNS = 210;
const MOST_ROWS = 130;
const GUTTER_PX = 48;
const NARROW_GUTTER_PX = 40;
const HEAD_PX = 32;
const RGBA_PARTS = 4;
const OPAQUE = 255;
/** How long a new sheet takes to replace the picture before it, and each of its cells. */
export const CHANGE_MS = 900;
const CELL_CHANGE_MS = 260;
const TEXT_FONT = "Archivo, system-ui, sans-serif";
/** The mark of the chosen cell: green, with a white edge that shows on every color. */
const MARK_LINES = [
  { color: "#ffffff", width: 5 },
  { color: "#00744f", width: 2.5 },
] as const;

/** Slow at both ends. */
export const smoothStep = (part: number): number => part * part * (3 - 2 * part);

export interface PictureSize {
  readonly cols: number;
  readonly rows: number;
}

export interface Picture extends PictureSize {
  readonly count: number;
  /** What the cells show, from 0 to 100, row by row. */
  readonly values: Float32Array;
  readonly pixels: ImageData;
  /** The picture with one pixel for each cell. */
  readonly small: CanvasRenderingContext2D;
}

export interface CanvasLook {
  readonly paper: string;
  readonly ink: string;
  readonly line: string;
  readonly soft: string;
  readonly head: string;
  /** The paper's red, green and blue. */
  readonly paperParts: readonly number[];
}

export interface CanvasView {
  readonly canvas: HTMLCanvasElement;
  readonly context: CanvasRenderingContext2D;
  picture: Picture;
  /** The picture that the present one replaces, while it does. */
  oldPixels: Uint8ClampedArray | null;
  changedAt: number;
  colors: Float32Array;
  look: CanvasLook;
  /** From 0, a sheet near by, to 1, the whole picture. */
  shown: number;
  picked: Point | null;
}

export interface SheetPlace {
  readonly width: number;
  readonly height: number;
  readonly gutter: number;
  readonly head: number;
  readonly cell: { readonly width: number; readonly height: number };
  readonly left: number;
  readonly top: number;
}

/** What one frame paints: the sheet's place, the cells that show, and the picture's strength. */
interface Frame {
  readonly place: SheetPlace;
  readonly first: Point;
  /** The column and the row after the last ones. */
  readonly end: Point;
  readonly strength: number;
  /** Moves a length to the nearest pixel of the screen. */
  readonly snap: (length: number) => number;
}

/** About 8 px for each cell, and larger ones on a large window. */
export function pictureSize(width: number, height: number): PictureSize {
  const cols = Math.min(
    MOST_COLUMNS,
    Math.round(width / (width < NARROW_PX ? NARROW_POINT_PX : POINT_PX)),
  );
  return { cols, rows: Math.min(MOST_ROWS, Math.round((height / width) * cols)) };
}

export function createPicture({ cols, rows }: PictureSize): Picture {
  const canvas = document.createElement("canvas");
  canvas.width = cols;
  canvas.height = rows;
  const small = canvas.getContext("2d");
  if (small === null) throw new Error("This browser has no canvas");
  const count = cols * rows;
  return {
    cols,
    rows,
    count,
    values: new Float32Array(count),
    pixels: new ImageData(cols, rows),
    small,
  };
}

export function readLook(section: HTMLElement, context: CanvasRenderingContext2D): CanvasLook {
  const of = colorsOf(section);
  const paper = of("--paper");
  // The canvas gives any color back as #rrggbb.
  context.fillStyle = paper;
  const hex = context.fillStyle;
  return {
    paper,
    ink: of("--ink"),
    line: of("--line"),
    soft: of("--soft"),
    head: of("--grid-head"),
    paperParts: [1, 3, 5].map((start) => Number.parseInt(hex.slice(start, start + 2), 16)),
  };
}

/** Where the sheet stands in the canvas. It shrinks towards the place where its numbers differ most. */
export function placeSheet({ canvas, picture, shown }: CanvasView, piece: Piece): SheetPlace {
  const { cols, rows } = picture;
  const { clientWidth: width, clientHeight: height } = canvas;
  const near = 1 - smoothStep(clamp(shown / 0.55, 0, 1));
  const gutter = (width < NARROW_PX ? NARROW_GUTTER_PX : GUTTER_PX) * near;
  const head = HEAD_PX * near;
  const last = { width: width / cols, height: height / rows };
  const zoom = smoothStep(shown);
  const cell = {
    width: FIRST_CELL.width * (last.width / FIRST_CELL.width) ** zoom,
    height: FIRST_CELL.height * (last.height / FIRST_CELL.height) ** zoom,
  };
  const { x, y } = piece.focus();
  const focus = { col: cols * x, row: rows * y };
  // At first a whole cell stands in the corner, as in any sheet.
  const start = {
    left: focus.col * (last.width - FIRST_CELL.width) - gutter,
    top: focus.row * (last.height - FIRST_CELL.height) - head,
  };
  return {
    width,
    height,
    gutter,
    head,
    cell,
    left: focus.col * (last.width - cell.width) - (start.left % FIRST_CELL.width) * (1 - zoom),
    top: focus.row * (last.height - cell.height) - (start.top % FIRST_CELL.height) * (1 - zoom),
  };
}

/** Colors the small picture; says whether it still changes from the sheet before. */
function color_pixels(view: CanvasView, strength: number, time: number): boolean {
  const { picture, colors } = view;
  const { cols, count, values, pixels, small } = picture;
  const { data: rgba } = pixels;
  const paper = view.look.paperParts;
  const since = time - view.changedAt;
  if (since >= CHANGE_MS) view.oldPixels = null;
  const old = view.oldPixels;
  for (let index = 0; index < count; index++) {
    const color_at = Math.round(values[index] ?? 0) * COLOR_PARTS;
    const pixel_at = index * RGBA_PARTS;
    let fresh = 1;
    if (old !== null) {
      // The new sheet comes in from the upper left, cell by cell.
      const wait =
        (((index % cols) / cols) * 0.75 + (index / count) * 0.25) * (CHANGE_MS - CELL_CHANGE_MS);
      fresh = clamp((since - wait) / CELL_CHANGE_MS, 0, 1);
    }
    for (let part = 0; part < COLOR_PARTS; part++) {
      const from = paper[part] ?? 0;
      const color = from + ((colors[color_at + part] ?? 0) - from) * strength;
      const before = old?.[pixel_at + part] ?? color;
      rgba[pixel_at + part] = fresh === 1 ? color : before + (color - before) * fresh;
    }
    rgba[pixel_at + COLOR_PARTS] = OPAQUE;
  }
  small.putImageData(pixels, 0, 0);
  return old !== null;
}

/** The sheet's lines, which step back as the picture appears. */
function paint_lines({ context, look }: CanvasView, frame: Frame): void {
  const { place, first, end, strength, snap } = frame;
  context.globalAlpha = 1 - 0.93 * strength;
  context.fillStyle = look.line;
  for (let col = first.col; col <= end.col; col++) {
    context.fillRect(snap(place.left + col * place.cell.width) - 1, 0, 1, place.height);
  }
  for (let row = first.row; row <= end.row; row++) {
    context.fillRect(0, snap(place.top + row * place.cell.height) - 1, place.width, 1);
  }
}

function paint_numbers({ context, look, colors, picture }: CanvasView, frame: Frame): void {
  const { place, first, end, strength } = frame;
  const { cell, left, top } = place;
  context.globalAlpha = clamp((cell.width - SMALLEST_TEXT_CELL) / 25, 0, 1);
  context.font = `${Math.min(15, cell.height * 0.47)}px ${TEXT_FONT}`;
  context.textAlign = "right";
  context.textBaseline = "middle";
  const padding = 7 * (cell.width / FIRST_CELL.width);
  for (let row = first.row; row < end.row; row++) {
    for (let col = first.col; col < end.col; col++) {
      const value = Math.round(picture.values[row * picture.cols + col] ?? 0);
      const color_at = value * COLOR_PARTS;
      const light =
        (colors[color_at] ?? 0) * 0.3 +
        (colors[color_at + 1] ?? 0) * 0.59 +
        (colors[color_at + 2] ?? 0) * 0.11;
      const on_color = light > 130 ? "#15101c" : "#ffffff";
      context.fillStyle = strength < 0.35 ? look.ink : on_color;
      context.fillText(
        String(value),
        left + (col + 1) * cell.width - padding,
        top + (row + 0.52) * cell.height,
      );
    }
  }
}

function paint_mark(context: CanvasRenderingContext2D, picked: Point, frame: Frame): void {
  const { place, snap } = frame;
  const { cell, left, top } = place;
  // A cell of the whole picture is small; its mark stands around it.
  const grow = Math.max(0, 5 - cell.width / 4);
  for (const { color, width } of MARK_LINES) {
    context.strokeStyle = color;
    context.lineWidth = width;
    context.strokeRect(
      snap(left + picked.col * cell.width) - grow,
      snap(top + picked.row * cell.height) - grow,
      cell.width + 2 * grow,
      cell.height + 2 * grow,
    );
  }
}

/** The sheet's letters and row numbers, which withdraw while it shrinks. */
function paint_headers({ context, look }: CanvasView, frame: Frame): void {
  const { place, first, end, snap } = frame;
  const { width, height, gutter, head, cell, left, top } = place;
  context.fillStyle = look.head;
  context.fillRect(0, 0, width, head);
  context.fillRect(0, 0, gutter, height);
  context.fillStyle = look.line;
  context.fillRect(0, snap(head) - 1, width, 1);
  context.fillRect(snap(gutter) - 1, 0, 1, height);
  context.fillStyle = look.soft;
  context.globalAlpha = clamp((cell.width - 34) / 40, 0, 1);
  context.textAlign = "center";
  context.textBaseline = "middle";

  context.save();
  context.font = `600 15px ${TEXT_FONT}`;
  context.beginPath();
  context.rect(gutter, 0, width, head);
  context.clip();
  for (let col = first.col; col < end.col; col++) {
    context.fillText(columnLetters(col), left + (col + 0.5) * cell.width, head - HEAD_PX / 2);
  }
  context.restore();

  context.save();
  context.font = `15px ${TEXT_FONT}`;
  context.beginPath();
  context.rect(0, head, gutter, height);
  context.clip();
  for (let row = first.row; row < end.row; row++) {
    context.fillText(String(row + 1), gutter / 2, top + (row + 0.52) * cell.height);
  }
  context.restore();
  context.globalAlpha = 1;
}

/** Paints one frame; says whether the picture still changes from the sheet before. */
export function paintCanvas(view: CanvasView, piece: Piece, time: number): boolean {
  const { canvas, context, picture, shown, picked } = view;
  const { cols, rows, small } = picture;
  const scale = devicePixelRatio;
  const place = placeSheet(view, piece);
  const { width, height, gutter, head, cell, left, top } = place;
  if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
  }
  context.setTransform(scale, 0, 0, scale, 0, 0);
  const strength = smoothStep(clamp((shown - 0.12) / 0.4, 0, 1));
  const is_changing = color_pixels(view, strength, time);
  context.imageSmoothingEnabled = false;
  context.drawImage(small.canvas, left, top, cols * cell.width, rows * cell.height);

  const frame: Frame = {
    place,
    first: {
      col: Math.max(0, Math.floor((gutter - left) / cell.width)),
      row: Math.max(0, Math.floor((head - top) / cell.height)),
    },
    end: {
      col: Math.min(cols, Math.ceil((width - left) / cell.width)),
      row: Math.min(rows, Math.ceil((height - top) / cell.height)),
    },
    strength,
    snap: (length) => Math.round(length * scale) / scale,
  };
  paint_lines(view, frame);
  if (cell.width > SMALLEST_TEXT_CELL) paint_numbers(view, frame);
  context.globalAlpha = 1;
  if (picked !== null) paint_mark(context, picked, frame);
  if (head > 0.5) paint_headers(view, frame);
  return is_changing;
}
