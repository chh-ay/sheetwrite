import { columnName } from "#grid/address";
import { type Cell, type Draft, type GridState, typingCell } from "#grid/state";
import type { Box, Region, Viewport } from "#grid/viewport";

import {
  KIND_BOOLEAN,
  KIND_ERROR,
  KIND_NUMBER,
  KIND_WAITING,
  ShownCells,
} from "./paint/shown-cells.js";
import { type Look, Looks, readTheme } from "./paint/theme.js";

/** A part of a region that has to be drawn, and how far the rest of the region moves first. */
interface Damage {
  readonly region: Region;
  readonly box: Box;
  readonly movedRight: number;
  readonly movedDown: number;
}

const TEXT_INSET = 5;
const OUTLINE_WIDTH = 2;
/** Puts a text in the middle of its line, by the height of a capital letter. */
const BASELINE_OF_FONT_SIZE = 0.36;

/** Two canvases, drawn in device pixels: the cells, and what lies over them. */
export class Painter {
  readonly #cells: CanvasRenderingContext2D;
  readonly #over: CanvasRenderingContext2D;
  readonly #viewport: Viewport;
  readonly #looks: Looks;
  /** Where the cells stood when they were drawn last. */
  #drawn: { readonly left: number; readonly top: number } | null = null;
  #areCellsOld = false;
  #damages: readonly Damage[] = [];
  #shown: readonly ShownCells[] = [];

  constructor(element: HTMLElement, viewport: Viewport) {
    this.#viewport = viewport;
    this.#looks = new Looks(readTheme(element, viewport.pixelRatio));
    this.#cells = addCanvas(element, viewport, false);
    this.#over = addCanvas(element, viewport, true);
  }

  /** Something in the cells has changed, so the next frame draws all of them. */
  forgetCells(): void {
    this.#areCellsOld = true;
  }

  /**
   * Asks the engine for what the next picture needs. If that fails, the old picture stays, and the
   * viewport goes back to it, because a press must select the cell that one sees.
   */
  read(view: (parts: Uint32Array) => Uint8Array): void {
    this.#damages = [];
    const damages = this.#damagesSinceDrawn();
    const parts = this.#partsOf(damages);
    try {
      this.#shown = parts.length > 0 ? ShownCells.read(view(parts)) : [];
      this.#damages = damages;
    } catch (error) {
      const { scrollLeft, scrollTop } = this.#viewport;
      const { left, top } = this.#drawn ?? { left: scrollLeft, top: scrollTop };
      this.#viewport.scrollBy(left - scrollLeft, top - scrollTop);
      throw error;
    }
  }

  draw(state: GridState): void {
    if (this.#damages.length > 0) this.#drawDamages();
    this.#drawOver(state);
  }

  #partsOf(damages: readonly Damage[]): Uint32Array {
    const parts = damages.filter(({ region }) => region.holds === "cells");
    return Uint32Array.from(
      parts.flatMap(({ region, box }) => {
        const rows = this.#viewport.rowsIn(box, region.scrollsRows);
        const columns = this.#viewport.columnsIn(box, region.scrollsColumns);
        return [
          rows.count,
          columns.count,
          ...Array.from({ length: rows.count }, (_, index) => rows.first + index),
          ...Array.from({ length: columns.count }, (_, index) => columns.first + index),
        ];
      }),
    );
  }

  #drawDamages(): void {
    for (const damage of this.#damages) this.#move(damage);

    const shown = this.#shown.values();
    for (const { region, box } of this.#damages) {
      this.#clipped(box, () => {
        if (region.holds === "cells") this.#drawCells(region, box, shown.next().value);
        else this.#drawHeader(region, box);
      });
    }

    this.#drawn = { left: this.#viewport.scrollLeft, top: this.#viewport.scrollTop };
    this.#areCellsOld = false;
  }

  #damagesSinceDrawn(): Damage[] {
    const { scrollLeft, scrollTop } = this.#viewport;
    const drawn = this.#areCellsOld ? null : this.#drawn;
    return this.#viewport.regions().flatMap((region): Damage[] => {
      const { box } = region;
      const movedRight = drawn && region.scrollsColumns ? drawn.left - scrollLeft : 0;
      const movedDown = drawn && region.scrollsRows ? drawn.top - scrollTop : 0;
      if (drawn && movedRight === 0 && movedDown === 0) return [];

      const width = Math.abs(movedRight);
      const height = Math.abs(movedDown);
      const isMoved = drawn && (width === 0 || height === 0);
      if (!isMoved || width >= box.width || height >= box.height) {
        return [{ region, box, movedRight: 0, movedDown: 0 }];
      }

      const strip =
        height > 0
          ? { ...box, height, y: movedDown < 0 ? box.y + box.height - height : box.y }
          : { ...box, width, x: movedRight < 0 ? box.x + box.width - width : box.x };
      return [{ region, box: strip, movedRight, movedDown }];
    });
  }

  /** Moves the picture that is there, so that only the new strip needs drawing. */
  #move({ region, movedRight, movedDown }: Damage): void {
    if (movedRight === 0 && movedDown === 0) return;

    const box = this.#viewport.pixelBox(region.box);
    const right = this.#viewport.pixels(movedRight);
    const down = this.#viewport.pixels(movedDown);
    const left = box.x + Math.max(right, 0);
    const top = box.y + Math.max(down, 0);
    const width = box.width - Math.abs(right);
    const height = box.height - Math.abs(down);
    const from = [left - right, top - down, width, height] as const;
    this.#cells.drawImage(this.#cells.canvas, ...from, left, top, width, height);
  }

  #drawCells(region: Region, box: Box, shown: ShownCells | undefined): void {
    if (!shown) return;

    const { theme } = this.#looks;
    const rows = this.#viewport.rowsIn(box, region.scrollsRows);
    const columns = this.#viewport.columnsIn(box, region.scrollsColumns);
    this.#fill(box, theme.background);

    for (let index = 0; index < rows.count * columns.count; index++) {
      const cell = this.#viewport.boxOf({
        row: rows.first + Math.floor(index / columns.count),
        column: columns.first + (index % columns.count),
      });
      const look = this.#looks.of(shown.lookAt(index));
      if (look.fill) this.#fill(cell, look.fill);
      this.#drawEdges(cell);

      const text = shown.textAt(index);
      if (shown.kindAt(index) === KIND_WAITING) this.#drawWaiting(cell);
      else if (text !== "") this.#drawText(text, cell, look, alignOf(shown.kindAt(index)));
    }
  }

  #drawHeader(region: Region, box: Box): void {
    const { theme } = this.#looks;
    const { headerBackground, headerText, fontSize, fontFamily } = theme;
    const look: Look = {
      font: `${fontSize}px ${fontFamily}`,
      color: headerText,
      fill: null,
      align: "center",
    };
    this.#fill(box, headerBackground);
    if (region.holds === "corner") return this.#drawEdges(region.box);

    const areRows = region.holds === "rowNumbers";
    const lines = areRows
      ? this.#viewport.rowsIn(box, region.scrollsRows)
      : this.#viewport.columnsIn(box, region.scrollsColumns);
    for (let line = lines.first; line < lines.first + lines.count; line++) {
      const at = this.#viewport.boxOf(
        areRows ? { row: line, column: 0 } : { row: 0, column: line },
      );
      const header = areRows
        ? { ...region.box, y: at.y, height: at.height }
        : { ...region.box, x: at.x, width: at.width };
      this.#drawEdges(header);
      this.#drawText(areRows ? String(line + 1) : columnName(line), header, look, "center");
    }
  }

  #drawText(text: string, cell: Box, look: Look, usualAlign: "left" | "center" | "right"): void {
    const paint = this.#cells;
    const align = look.align ?? usualAlign;
    paint.font = look.font;
    paint.fillStyle = look.color;
    paint.textAlign = align;

    const places = { left: TEXT_INSET, center: cell.width / 2, right: cell.width - TEXT_INSET };
    const x = this.#viewport.pixels(cell.x + places[align]);
    const y = this.#baselineIn(cell);
    const room = this.#viewport.pixels(cell.width - 2 * TEXT_INSET);
    // Hardly a sign is wider than high, so most texts fit for sure, without being measured.
    if (text.length * this.#looks.theme.fontSize <= room) return paint.fillText(text, x, y);

    this.#clipped(cell, () => paint.fillText(text, x, y));
  }

  #drawWaiting({ x, y, width, height }: Box): void {
    this.#fill(
      { x: x + TEXT_INSET, y: y + height / 3, width: width / 2, height: height / 3 },
      this.#looks.theme.line,
    );
  }

  #drawEdges({ x, y, width, height }: Box): void {
    const { line } = this.#looks.theme;
    this.#fill({ x: x + width - 1, y, width: 1, height }, line);
    this.#fill({ x, y: y + height - 1, width, height: 1 }, line);
  }

  #drawOver(state: GridState): void {
    const { sheetId, draft, nextCell, sending } = state;
    const paint = this.#over;
    paint.clearRect(0, 0, paint.canvas.width, paint.canvas.height);
    for (const entry of draft && nextCell ? [...sending, draft] : sending) {
      if (entry.sheetId === sheetId) this.#drawEntry(entry);
    }
    if (draft && !nextCell) return;

    this.#drawInPaneOf(typingCell(state), ({ x, y, width, height }) => {
      paint.strokeStyle = this.#looks.theme.selectionBorder;
      paint.lineWidth = this.#viewport.pixels(OUTLINE_WIDTH);
      paint.strokeRect(x, y, width, height);
    });
  }

  /** What somebody has entered is seen at once, also when its answer takes longer. */
  #drawEntry({ cell, text }: Draft): void {
    const paint = this.#over;
    const { background, fontSize, fontFamily, text: color } = this.#looks.theme;
    this.#drawInPaneOf(cell, ({ x, y, width, height }) => {
      const line = this.#viewport.pixels(1);
      paint.fillStyle = background;
      paint.fillRect(x, y, width - line, height - line);
      paint.font = `${fontSize}px ${fontFamily}`;
      paint.fillStyle = color;
      const left = x + this.#viewport.pixels(TEXT_INSET);
      paint.fillText(text, left, this.#baselineIn(this.#viewport.boxOf(cell)));
    });
  }

  /** A cell under a header or a frozen pane must not shine through. */
  #drawInPaneOf(cell: Cell, draw: (box: Box) => void): void {
    const pane = this.#viewport.paneOf(cell);
    if (!pane) return;

    this.#clipped(
      pane,
      () => draw(this.#viewport.pixelBox(this.#viewport.boxOf(cell))),
      this.#over,
    );
  }

  #baselineIn({ y, height }: Box): number {
    const { fontSize } = this.#looks.theme;
    return this.#viewport.pixels(y + height / 2) + Math.round(fontSize * BASELINE_OF_FONT_SIZE);
  }

  #fill(box: Box, color: string): void {
    const { x, y, width, height } = this.#viewport.pixelBox(box);
    this.#cells.fillStyle = color;
    this.#cells.fillRect(x, y, width, height);
  }

  #clipped(box: Box, draw: () => void, paint = this.#cells): void {
    const { x, y, width, height } = this.#viewport.pixelBox(box);
    paint.save();
    paint.beginPath();
    paint.rect(x, y, width, height);
    paint.clip();
    draw();
    paint.restore();
  }
}

function alignOf(kind: number): "left" | "center" | "right" {
  if (kind === KIND_NUMBER) return "right";
  return kind === KIND_BOOLEAN || kind === KIND_ERROR ? "center" : "left";
}

function addCanvas(
  element: HTMLElement,
  { width, height, pixelRatio }: Viewport,
  isOver: boolean,
): CanvasRenderingContext2D {
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(width * pixelRatio);
  canvas.height = Math.round(height * pixelRatio);
  canvas.style.width = `${width}px`;
  canvas.style.height = `${height}px`;
  element.append(canvas);

  const paint = canvas.getContext("2d", { alpha: isOver });
  if (!paint) throw new Error("This browser gives no canvas to draw on.");
  return paint;
}
