/**
 * The painter of Excel's alignment options beyond left, center, right and
 * indent: text turned by an angle, stacked letters (Vertical Text), lines that
 * Justify or Distributed spread over the cell, Fill, Center Across Selection
 * and Shrink to fit. canvas-paint.ts loads it the first time a painted cell
 * uses one of them, so a sheet without them never downloads it; until then
 * such a cell paints as level text and the grid repaints once it is in. The
 * painter hands it the primitives they share (`TextPaintKit`) and the frame's
 * state (`TextFrame`), so this module imports none of canvas-paint.ts.
 */

import type { CellScalar } from "./types/cell.js";
import type { PaintedAlign, PaintedStyle, PaintedVerticalAlign } from "./types/painted-style.js";

type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/** A cell's text and the box the Excel alignment painter lays it out in. */
interface AlignedText {
  readonly style: PaintedStyle;
  /** The resolved alignment: General is already left, center or right. */
  readonly align: PaintedAlign;
  readonly value: CellScalar;
  /** The text before it is fitted to the cell, a number in its format. */
  readonly text: string;
  /** A General number's texts in less room, when it may not fit. */
  readonly narrow: readonly string[] | undefined;
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
  /** Where a filter header's text box ends; undefined for other cells. */
  readonly textRight: number | undefined;
  /** The empty cells Center Across Selection may cover: from `spillX`, `spillW` wide. */
  readonly spillX: number;
  readonly spillW: number;
  readonly zoom: number;
  readonly fontPx: number;
}

/** The painter's text primitives, which this module draws with. */
export interface TextPaintKit {
  /** A text line's height, in ems of its font size. */
  readonly lineHeightEm: number;
  /** Gap between a top- or bottom-aligned block and the cell edge, unzoomed. */
  readonly verticalTextPad: number;
  /** Space between a cell's text and its gridlines at `zoom`. */
  padding(zoom: number): number;
  /** How far `style`'s indent moves its text at `zoom`. */
  indentWidth(style: PaintedStyle, zoom: number): number;
  /** Whether `style` lays its text out in lines. */
  wrapsText(style: PaintedStyle): boolean;
  clip(ctx: Ctx, x: number, y: number, w: number, h: number): void;
  /** At most `maxLines` lines of `text` wrapped to `width`. */
  layoutLines(ctx: Ctx, text: string, width: number, maxLines: number): string[];
  /** Top edge of a block `blockHeight` tall placed in the cell by `vertical`. */
  blockTop(
    vertical: PaintedVerticalAlign,
    y: number,
    h: number,
    blockHeight: number,
    zoom: number,
  ): number;
  fillAligned(
    ctx: Ctx,
    text: string,
    align: PaintedAlign,
    x: number,
    w: number,
    cy: number,
    pad: number,
  ): void;
  decorate(
    ctx: Ctx,
    style: PaintedStyle,
    text: string,
    align: PaintedAlign,
    x: number,
    w: number,
    cy: number,
    fontPx: number,
    pad: number,
  ): void;
  decorateRun(
    ctx: Ctx,
    style: PaintedStyle,
    left: number,
    width: number,
    cy: number,
    fontPx: number,
    /** The cell's text area, which accounting underlines span. */
    span: { left: number; width: number },
  ): void;
}

/** What the frame being painted provides: its fonts, number fitting and gridline gaps. */
export interface TextFrame {
  /** The canvas font of `style` at `fontPx` canvas pixels. */
  fontAt(style: PaintedStyle, fontPx: number): string;
  /** A number's text as it fits `width`: narrowed, or `#` marks. */
  fitNumber(
    value: number,
    text: string,
    narrow: readonly string[] | undefined,
    width: number,
  ): string;
  /** Leaves out the vertical gridlines a run crosses between `left` and `right`. */
  hideGridlines(top: number, bottom: number, left: number, right: number): void;
}

export interface ExcelTextLayout {
  /** Paints `cell`'s text, inside its own save and restore. */
  paint(ctx: Ctx, kit: TextPaintKit, frame: TextFrame, cell: AlignedText): void;
}

/**
 * The span text lays out in, between `box_x` and `box_x + box_w`: inside the
 * cell padding, and an indent in from the edge the alignment starts from,
 * both edges for Distributed.
 */
function text_span(
  kit: TextPaintKit,
  cell: AlignedText,
  box_x: number,
  box_w: number,
): { readonly left: number; readonly width: number } {
  const pad = kit.padding(cell.zoom);
  const indent = kit.indentWidth(cell.style, cell.zoom);
  const { align } = cell;
  const left = box_x + pad + (align === "left" || align === "distributed" ? indent : 0);
  const right = box_x + box_w - pad - (align === "right" || align === "distributed" ? indent : 0);
  return { left, width: Math.max(0, right - left) };
}

/** Where a line of each alignment sits when it is not spread or repeated. */
function line_align(align: PaintedAlign): "left" | "center" | "right" {
  if (align === "right") return "right";
  return align === "center" || align === "centerAcrossSelection" || align === "distributed"
    ? "center"
    : "left";
}

const DEGREES_PER_HALF_TURN = 180;
/** A line that wrapped ends in the space it broke at; a paragraph's last line does not. */
const WRAPPED_LINE_END = /\s$/;
const WHITESPACE_RUN = /\s+/;
let grapheme_segmenter: Intl.Segmenter | undefined;

/**
 * The top of the first of `count` lines and the distance from one line's top
 * to the next. Vertical Justify puts the first line at the top and the last
 * at the bottom; Distributed leaves the same space above, between and below
 * the lines. A block that does not fit starts at the top, as elsewhere.
 */
function line_rows(
  kit: TextPaintKit,
  vertical: PaintedVerticalAlign,
  y: number,
  h: number,
  count: number,
  line_height: number,
  zoom: number,
): { readonly top: number; readonly step: number } {
  const block = count * line_height;
  const free = h - block;
  if (free > 0 && vertical === "justify" && count > 1) {
    const pad = Math.min(kit.verticalTextPad * zoom, free / 2);
    return { top: y + pad, step: (h - 2 * pad - line_height) / (count - 1) };
  }

  if (free > 0 && vertical === "distributed") {
    const gap = free / (count + 1);
    return { top: y + gap, step: line_height + gap };
  }

  const top = kit.blockTop(vertical === "justify" ? "top" : vertical, y, h, block, zoom);
  return { top, step: line_height };
}

/**
 * Draws the words of `line` from `left` to `left + width`, sharing the space
 * between them out evenly. Draws nothing and returns false for one word.
 */
function fill_spread_line(
  ctx: Ctx,
  line: string,
  left: number,
  width: number,
  cy: number,
): boolean {
  const words = line.trim().split(WHITESPACE_RUN);
  if (words.length < 2) return false;

  const widths = words.map((word) => ctx.measureText(word).width);
  let words_width = 0;
  for (const word_width of widths) words_width += word_width;
  const gap = (width - words_width) / (words.length - 1);
  ctx.textAlign = "left";
  let word_x = left;
  for (let index = 0; index < words.length; index++) {
    ctx.fillText(words[index] ?? "", word_x, cy);
    word_x += (widths[index] ?? 0) + gap;
  }
  return true;
}

/**
 * Text in lines: Wrap text, Justify and Distributed. Justify spreads each
 * line that wrapped to both edges, Distributed every line; vertical Justify
 * and Distributed space the lines over the cell's height.
 */
function paint_lines(ctx: Ctx, kit: TextPaintKit, cell: AlignedText, box_w: number): void {
  const { style, align, x, y, h, fontPx: font_px } = cell;
  kit.clip(ctx, x, y, box_w, h);

  const { left, width } = text_span(kit, cell, x, box_w);
  const line_height = font_px * kit.lineHeightEm;
  // A block taller than the cell starts at its top, so no line past the first
  // one below the cell can show.
  const lines = kit.layoutLines(ctx, cell.text, width, Math.floor(h / line_height) + 1);
  const rows = line_rows(kit, style.verticalAlign, y, h, lines.length, line_height, cell.zoom);
  const placed = line_align(align);
  const decorated = Boolean(style.underline) || style.strikethrough === true;

  for (let index = 0; index < lines.length; index++) {
    const line_top = rows.top + index * rows.step;
    if (line_top >= y + h) break;

    const line = lines[index] ?? "";
    const cy = line_top + line_height / 2;
    const spread =
      align === "distributed" ||
      (align === "justify" && index < lines.length - 1 && WRAPPED_LINE_END.test(line));
    if (spread && fill_spread_line(ctx, line, left, width, cy)) {
      if (decorated) kit.decorateRun(ctx, style, left, width, cy, font_px, { left, width });
      continue;
    }

    kit.fillAligned(ctx, line, placed, left, width, cy, 0);
    if (decorated) kit.decorate(ctx, style, line, placed, left, width, cy, font_px, 0);
  }
}

/**
 * Text at an angle. Its lines are laid out level, then turned about the
 * middle of the box they turn into, and that box sits in the cell as level
 * text would: left, right or centered, and at the top, middle or bottom.
 */
function paint_rotated(
  ctx: Ctx,
  kit: TextPaintKit,
  cell: AlignedText,
  box_w: number,
  wraps: boolean,
  degrees: number,
): void {
  const { style, align, x, y, h, zoom, fontPx: font_px } = cell;
  kit.clip(ctx, x, y, box_w, h);

  const radians = (degrees * Math.PI) / DEGREES_PER_HALF_TURN;
  const cos = Math.abs(Math.cos(radians));
  const sin = Math.abs(Math.sin(radians));
  const line_height = font_px * kit.lineHeightEm;
  const { left, width } = text_span(kit, cell, x, box_w);
  // Wrapped lines break where they would leave the cell: at its height for
  // steep angles, at its width for shallow ones.
  const room = sin > cos ? (h - 2 * kit.verticalTextPad * zoom) / sin : width / cos;
  const max_lines = Math.ceil((box_w + h) / line_height) + 1;
  const lines = wraps ? kit.layoutLines(ctx, cell.text, Math.max(0, room), max_lines) : [cell.text];

  let block_w = 0;
  for (const line of lines) block_w = Math.max(block_w, ctx.measureText(line).width);
  const block_h = lines.length * line_height;
  const turned_w = block_w * cos + block_h * sin;
  const turned_h = block_w * sin + block_h * cos;
  const turned_left =
    align === "left"
      ? left
      : align === "right"
        ? left + width - turned_w
        : left + (width - turned_w) / 2;
  const turned_top = kit.blockTop(style.verticalAlign, y, h, turned_h, zoom);
  ctx.translate(turned_left + turned_w / 2, turned_top + turned_h / 2);
  ctx.rotate(-radians);

  const placed = align === "left" || align === "right" ? align : "center";
  const decorated = Boolean(style.underline) || style.strikethrough === true;
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index] ?? "";
    const cy = (index + 0.5) * line_height - block_h / 2;
    kit.fillAligned(ctx, line, placed, -block_w / 2, block_w, cy, 0);
    if (decorated) kit.decorate(ctx, style, line, placed, -block_w / 2, block_w, cy, font_px, 0);
  }
}

/**
 * Vertical Text: one letter under the other, each centered in its column.
 * Wrapped text starts a new column where the cell's height ends.
 */
function paint_stacked(
  ctx: Ctx,
  kit: TextPaintKit,
  cell: AlignedText,
  box_w: number,
  wraps: boolean,
): void {
  const { style, align, text, x, y, h, zoom, fontPx: font_px } = cell;
  kit.clip(ctx, x, y, box_w, h);

  // Letters are graphemes, so an accent or an emoji stays whole.
  grapheme_segmenter ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const letters = Array.from(grapheme_segmenter.segment(text), (part) => part.segment);
  const line_height = font_px * kit.lineHeightEm;
  const per_column = wraps
    ? Math.max(1, Math.floor((h - 2 * kit.verticalTextPad * zoom) / line_height))
    : letters.length;
  let column_w = 0;
  for (const letter of letters) column_w = Math.max(column_w, ctx.measureText(letter).width);
  const block_w = Math.ceil(letters.length / per_column) * column_w;
  const block_h = Math.min(letters.length, per_column) * line_height;
  const { left, width } = text_span(kit, cell, x, box_w);
  const block_left =
    align === "left"
      ? left
      : align === "right"
        ? left + width - block_w
        : left + (width - block_w) / 2;
  const top = kit.blockTop(style.verticalAlign, y, h, block_h, zoom);

  ctx.textAlign = "center";
  for (let index = 0; index < letters.length; index++) {
    const cy = top + ((index % per_column) + 0.5) * line_height;
    if (cy - line_height / 2 >= y + h) continue;
    const column = Math.floor(index / per_column);
    ctx.fillText(letters[index] ?? "", block_left + (column + 0.5) * column_w, cy);
  }
}

/**
 * One line of text. Fill repeats it across the cell; Center Across Selection
 * centers it over the empty cells to its right that share the alignment;
 * Shrink to fit draws text wider than the cell in the font size that fits.
 */
function paint_line(
  ctx: Ctx,
  kit: TextPaintKit,
  frame: TextFrame,
  cell: AlignedText,
  box_w: number,
): void {
  const { style, align, value, x, y, w, h, zoom } = cell;
  const across = align === "centerAcrossSelection";
  const box_x = across ? cell.spillX : x;
  const span_w = across ? cell.spillW : box_w;
  kit.clip(ctx, box_x, y, span_w, h);

  const { left, width } = text_span(kit, cell, box_x, span_w);
  let text = cell.text;
  let font_px = cell.fontPx;
  const run_width = style.shrinkToFit === true ? ctx.measureText(text).width : 0;
  if (run_width > width) {
    // The caller's save restores the font afterwards.
    font_px = (font_px * width) / run_width;
    ctx.font = frame.fontAt(style, font_px);
  } else {
    if (typeof value === "number") {
      text = frame.fitNumber(value, text, cell.narrow, width);
    }

    const unit_width = align === "fill" ? ctx.measureText(text).width : 0;
    if (unit_width > 0) text = text.repeat(Math.max(1, Math.floor(width / unit_width)));
  }

  const vertical = style.verticalAlign;
  const line_height = font_px * kit.lineHeightEm;
  const cy =
    vertical === "middle" || vertical === "distributed"
      ? y + h / 2
      : kit.blockTop(vertical === "justify" ? "top" : vertical, y, h, line_height, zoom) +
        line_height / 2;
  const placed = line_align(align);
  kit.fillAligned(ctx, text, placed, left, width, cy, 0);

  // A centered run that leaves its cell hides the gridlines it crosses, as spilled text does.
  if (across) {
    const drawn_width = ctx.measureText(text).width;
    const run_left = left + (width - drawn_width) / 2;
    const span_left = Math.max(box_x, run_left);
    const span_right = Math.min(box_x + span_w, run_left + drawn_width);
    if (span_left < x || span_right > x + w) frame.hideGridlines(y, y + h, span_left, span_right);
  }

  if (style.underline || style.strikethrough) {
    kit.decorate(ctx, style, text, placed, left, width, cy, font_px, 0);
  }
}

/** Paints `cell`'s text by its rotation, then by whether it wraps; a number never wraps. */
function paint(ctx: Ctx, kit: TextPaintKit, frame: TextFrame, cell: AlignedText): void {
  const box_w =
    cell.textRight === undefined ? cell.w : cell.textRight + kit.padding(cell.zoom) - cell.x;
  const rotation = cell.style.textRotation;
  const wraps = typeof cell.value !== "number" && kit.wrapsText(cell.style);

  ctx.save();
  if (rotation === "vertical") paint_stacked(ctx, kit, cell, box_w, wraps);
  else if (rotation) paint_rotated(ctx, kit, cell, box_w, wraps, rotation);
  else if (wraps) paint_lines(ctx, kit, cell, box_w);
  else paint_line(ctx, kit, frame, cell, box_w);
  ctx.restore();
}

export const EXCEL_TEXT_LAYOUT: ExcelTextLayout = { paint };
