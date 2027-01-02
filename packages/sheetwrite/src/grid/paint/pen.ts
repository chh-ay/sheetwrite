import type { HorizontalPlace, Look, PaintedLine } from "#grid/paint/theme";
import { wrapText } from "#grid/paint/wrap-text";
import type { Box, Viewport } from "#grid/viewport";

/** From a text to the cell's left or right edge. */
export const TEXT_INSET = 5;
/** From a text to the cell's upper or lower edge. */
const TEXT_MARGIN = 3;
/** Height of a capital letter, by the size of the font. */
const CAPITAL_HEIGHT = 0.72;
/** Of a line of text, by the size of the font. */
const LINE_HEIGHT = 1.2;
const DASHES: Readonly<Record<PaintedLine["style"], readonly number[]>> = {
  solid: [],
  dashed: [4, 2],
  dotted: [1, 1],
};

/** Draws on one canvas. Boxes come in CSS pixels and land on whole device pixels. */
export class Pen {
  readonly paint: CanvasRenderingContext2D;
  readonly #viewport: Viewport;

  constructor(element: HTMLElement, viewport: Viewport, isOver: boolean) {
    this.#viewport = viewport;
    const canvas = document.createElement("canvas");
    element.append(canvas);

    const paint = canvas.getContext("2d", { alpha: isOver });
    if (!paint) throw new Error("This browser gives no canvas to draw on.");
    this.paint = paint;
    this.resize();
  }

  /** Takes the size of the grid, and loses what was drawn. */
  resize(): void {
    const { width, height, pixelRatio } = this.#viewport;
    const { canvas } = this.paint;
    canvas.width = Math.round(width * pixelRatio);
    canvas.height = Math.round(height * pixelRatio);
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;
  }

  clear(): void {
    this.paint.clearRect(0, 0, this.paint.canvas.width, this.paint.canvas.height);
  }

  fill(box: Box, color: string): void {
    const { x, y, width, height } = this.#viewport.pixelBox(box);
    this.paint.fillStyle = color;
    this.paint.fillRect(x, y, width, height);
  }

  clipped(box: Box, draw: () => void): void {
    const { x, y, width, height } = this.#viewport.pixelBox(box);
    this.paint.save();
    this.paint.beginPath();
    this.paint.rect(x, y, width, height);
    this.paint.clip();
    draw();
    this.paint.restore();
  }

  /** The lines of the sheet, at the cell's right and lower edge. */
  edges({ x, y, width, height }: Box, color: string): void {
    this.fill({ x: x + width - 1, y, width: 1, height }, color);
    this.fill({ x, y: y + height - 1, width, height: 1 }, color);
  }

  /**
   * A border lies on the lines of the sheet. Those at the top and on the left belong to the
   * neighbours, so a cell draws one pixel outside of itself.
   */
  border(cell: Box, { border, color }: Look): void {
    if (!border) return;
    const { x, y, width, height } = cell;
    const { top, right, bottom, left } = border;
    if (top) this.#line({ x: x - 1, y: y - 1, width: width + 1, height: top.width }, top, color);
    if (left) {
      this.#line({ x: x - 1, y: y - 1, width: left.width, height: height + 1 }, left, color);
    }
    if (bottom) {
      const at = y + height - bottom.width;
      this.#line({ x: x - 1, y: at, width: width + 1, height: bottom.width }, bottom, color);
    }
    if (right) {
      const at = x + width - right.width;
      this.#line({ x: at, y: y - 1, width: right.width, height: height + 1 }, right, color);
    }
  }

  /** How wide a text may be in a cell, in device pixels. */
  roomIn(cell: Box, { indent }: Look): number {
    return this.#viewport.pixels(cell.width - indent - 2 * TEXT_INSET);
  }

  widthOf(text: string, { font }: Look): number {
    this.paint.font = font;
    return this.paint.measureText(text).width;
  }

  /** A block of lines that is higher than the cell begins at its top, so that one can read it. */
  wrappedText(text: string, cell: Box, look: Look, usualAlign: HorizontalPlace): void {
    const lineHeight = Math.round(look.fontSize * LINE_HEIGHT);
    const height = this.#viewport.pixels(cell.height);
    const linesMax = Math.ceil(height / lineHeight);
    const room = this.roomIn(cell, look);
    // Hardly a sign is wider than high, so a short text needs no measuring.
    const fits = (line: string): boolean =>
      line.length * look.fontSize <= room || this.widthOf(line.trimEnd(), look) <= room;
    const lines = wrapText(text, linesMax, fits);
    const rest = (lines.length - 1) * lineHeight;
    const vertical = lines.length * lineHeight > height ? "top" : look.vertical;
    const above = { top: 0, middle: Math.round(rest / 2), bottom: rest }[vertical];

    const place = { ...look, vertical };
    for (const [index, line] of lines.entries()) {
      this.text(line, cell, place, usualAlign, index * lineHeight - above);
    }
  }

  text(text: string, cell: Box, look: Look, usualAlign: HorizontalPlace, lower = 0): void {
    const { paint } = this;
    const align = look.align ?? usualAlign;
    paint.font = look.font;
    paint.fillStyle = look.color;
    paint.textAlign = align;

    const inset = TEXT_INSET + look.indent;
    const places = { left: inset, center: cell.width / 2, right: cell.width - inset };
    const x = this.#viewport.pixels(cell.x + places[align]);
    const y = this.baselineIn(cell, look) + lower;
    const draw = (): void => {
      paint.fillText(text, x, y);
      if (look.underlines > 0 || look.isStruck) this.#linesOfText(text, x, y, align, look);
    };

    const isLow =
      lower === 0 &&
      look.underlines < 2 &&
      look.fontSize <= this.#viewport.pixels(cell.height - 2 * TEXT_MARGIN);
    // Hardly a sign is wider than high, so most texts fit for sure, without being measured.
    if (isLow && text.length * look.fontSize <= this.roomIn(cell, look)) draw();
    else this.clipped(withoutEdges(cell), draw);
  }

  baselineIn({ y, height }: Box, { fontSize, vertical }: Pick<Look, "fontSize" | "vertical">) {
    const capital = Math.round(fontSize * CAPITAL_HEIGHT);
    const margin = this.#viewport.pixels(TEXT_MARGIN);
    if (vertical === "top") return this.#viewport.pixels(y) + margin + capital;
    if (vertical === "middle") {
      return this.#viewport.pixels(y + height / 2) + Math.round(capital / 2);
    }
    return (
      this.#viewport.pixels(y + height) - margin - Math.round((fontSize * (1 - CAPITAL_HEIGHT)) / 2)
    );
  }

  #linesOfText(text: string, x: number, y: number, align: HorizontalPlace, look: Look): void {
    const { paint } = this;
    const { width } = paint.measureText(text);
    const starts = { left: x, center: x - width / 2, right: x - width };
    const thickness = Math.max(Math.round(look.fontSize / 14), 1);
    const line = (at: number): void =>
      paint.fillRect(Math.round(starts[align]), at, Math.round(width), thickness);

    for (let count = 1; count <= look.underlines; count++)
      line(y + 2 * count * thickness - thickness);
    if (look.isStruck) line(y - Math.round(look.fontSize * 0.3));
  }

  /** As a stroke through the middle of the box, for the dashes. */
  #line(box: Box, { color, style }: PaintedLine, usualColor: string): void {
    if (style === "solid") return this.fill(box, color ?? usualColor);

    const { paint } = this;
    const { x, y, width, height } = this.#viewport.pixelBox(box);
    const isAcross = width > height;
    const thickness = isAcross ? height : width;
    paint.save();
    paint.strokeStyle = color ?? usualColor;
    paint.lineWidth = thickness;
    paint.setLineDash(DASHES[style].map((length) => length * thickness));
    paint.beginPath();
    paint.moveTo(isAcross ? x : x + width / 2, isAcross ? y + height / 2 : y);
    paint.lineTo(isAcross ? x + width : x + width / 2, isAcross ? y + height / 2 : y + height);
    paint.stroke();
    paint.restore();
  }
}

/** When a neighbour comes into sight, a cell's outermost pixels are drawn again without its text. */
function withoutEdges({ x, y, width, height }: Box): Box {
  return { x: x + 1, y: y + 1, width: width - 2, height: height - 2 };
}
