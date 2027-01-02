import { columnName } from "#grid/address";
import { type Area, areaBetween } from "#grid/selection";
import { type Cell, type Draft, type GridState, waitingIn } from "#grid/state";
import type { Box, Region, Size, Viewport } from "#grid/viewport";

import { fitNumbers, type PaintedCell, type ShortenNumbers } from "./paint/fit-numbers.js";
import { OverPainter, type WaitingText } from "./paint/over.js";
import { Pen, TEXT_INSET } from "./paint/pen.js";
import {
  KIND_BOOLEAN,
  KIND_ERROR,
  KIND_NUMBER,
  KIND_TEXT,
  KIND_WAITING,
  ShownCells,
} from "./paint/shown-cells.js";
import { type HorizontalPlace, Looks, type PaintedBorder, readTheme } from "./paint/theme.js";

/** A part of a region that has to be drawn, and how far the rest of the region moves first. */
interface Damage {
  readonly region: Region;
  readonly box: Box;
  readonly movedRight: number;
  readonly movedDown: number;
}

/** What the painter asks the workbook. */
export interface PaintedWorkbook {
  /** `null` when its engine has stopped. */
  view(parts: Uint32Array): Uint8Array | null;
  readonly shortenNumbers: ShortenNumbers;
}

/** Two canvases, drawn in device pixels: the cells, and what lies over them. */
export class Painter {
  readonly #pen: Pen;
  readonly #over: OverPainter;
  readonly #viewport: Viewport;
  readonly #element: HTMLElement;
  #looks: Looks;
  /** The size of the canvases. */
  #size: Size;
  /** Where the cells stood when they were drawn last; `null` while nothing is drawn. */
  #drawn: { readonly left: number; readonly top: number } | null = null;
  #areCellsOld = false;
  #damages: readonly Damage[] = [];
  /** For each damage that holds cells. */
  #cells: readonly (readonly PaintedCell[])[] = [];
  #waiting: readonly WaitingText[] = [];

  constructor(element: HTMLElement, viewport: Viewport) {
    const theme = readTheme(element, viewport.pixelRatio);
    this.#element = element;
    this.#viewport = viewport;
    this.#size = viewport.size;
    this.#looks = new Looks(theme, viewport.pixelRatio);
    this.#pen = new Pen(element, viewport, false);
    this.#over = new OverPainter(new Pen(element, viewport, true), viewport, this.#looks);
  }

  /** For another workbook: its first picture may fail, and the old one must not stand in for it. */
  clear(): void {
    const { width, height } = this.#viewport;
    this.#pen.fill({ x: 0, y: 0, width, height }, this.#looks.theme.background);
    this.#drawn = null;
  }

  /** Something in the cells has changed, so the next frame draws all of them. */
  forgetCells(): void {
    this.#areCellsOld = true;
  }

  /**
   * Asks the workbook for what the next picture needs. Without an answer, the old picture stays,
   * and the viewport goes back to it, because a press must select the cell that one sees. Tells
   * whether there was an answer.
   */
  read(workbook: PaintedWorkbook, state: GridState): boolean {
    const { pixelRatio } = this.#viewport;
    if (this.#looks.pixelRatio !== pixelRatio) {
      this.#looks = new Looks(readTheme(this.#element, pixelRatio), pixelRatio);
    }
    const entries = waitingIn(state).filter(({ cell }) => this.#viewport.isInSight(cell));
    this.#waiting = entries.map((entry) => ({
      ...entry,
      look: this.#looks.of("{}"),
      block: areaBetween(entry.cell, entry.cell, null),
    }));
    this.#damages = [];
    const damages = this.#damagesSinceDrawn();
    const withCells = damages.filter(({ region }) => region.holds === "cells");
    const parts = this.#partsOf(withCells, entries);
    const packed = parts.length > 0 ? workbook.view(parts) : null;
    if (parts.length > 0 && !packed) return this.#goBack();

    const shown = packed ? ShownCells.read(packed) : [];
    const cells: PaintedCell[][] = [];
    for (const [index, damage] of withCells.entries()) {
      const fitted = fitNumbers(
        this.#cellsOf(damage, shown[index]!),
        this.#pen,
        workbook.shortenNumbers,
      );
      if (!fitted) return this.#goBack();
      cells.push(fitted);
    }
    this.#waiting = entries.map((entry, index) => {
      const cell = shown[withCells.length + index]!;
      const block = cell.merges[0]?.area ?? areaBetween(entry.cell, entry.cell, null);
      return { ...entry, look: this.#looks.of(cell.lookAt(0)), block };
    });
    this.#cells = cells;
    this.#damages = damages;
    return true;
  }

  #goBack(): false {
    const { scrollLeft, scrollTop } = this.#viewport;
    const { left, top } = this.#drawn ?? { left: scrollLeft, top: scrollTop };
    this.#viewport.scrollBy(left - scrollLeft, top - scrollTop);
    return false;
  }

  draw(state: GridState): void {
    if (this.#damages.length > 0) this.#drawDamages();
    this.#over.draw(state, this.#waiting);
  }

  /** The cells that have to be drawn, then each cell with a waiting text, for its look. */
  #partsOf(damages: readonly Damage[], entries: readonly Draft[]): Uint32Array {
    const drawn = damages.flatMap(({ region, box }) => {
      const rows = this.#viewport.rowsIn(box, region.scrollsRows);
      const columns = this.#viewport.columnsIn(box, region.scrollsColumns);
      return [
        rows.count,
        columns.count,
        ...Array.from({ length: rows.count }, (_, index) => rows.first + index),
        ...Array.from({ length: columns.count }, (_, index) => columns.first + index),
      ];
    });
    const waiting = entries.flatMap(({ cell }) => [1, 1, cell.row, cell.column]);
    return Uint32Array.from([...drawn, ...waiting]);
  }

  #cellsOf({ region, box }: Damage, shown: ShownCells): PaintedCell[] {
    const rows = this.#viewport.rowsIn(box, region.scrollsRows);
    const columns = this.#viewport.columnsIn(box, region.scrollsColumns);
    const cellWith = (index: number, cellBox: Box): PaintedCell => ({
      box: cellBox,
      look: this.#looks.of(shown.lookAt(index), shown.sectionColorAt(index)),
      kind: shown.kindAt(index),
      text: shown.textAt(index),
      value: shown.valueAt(index),
      generalLocale: shown.generalLocaleAt(index),
      isCovered: false,
    });
    const cells = Array.from({ length: rows.count * columns.count }, (_, index) => {
      const row = rows.first + Math.floor(index / columns.count);
      const column = columns.first + (index % columns.count);
      return cellWith(index, this.#viewport.boxOf({ row, column }));
    });

    for (const { area, firstCell } of shown.merges) {
      const { first, last } = area;
      const lastRow = Math.min(last.row, rows.first + rows.count - 1);
      const lastColumn = Math.min(last.column, columns.first + columns.count - 1);
      for (let row = Math.max(first.row, rows.first); row <= lastRow; row++) {
        for (let column = Math.max(first.column, columns.first); column <= lastColumn; column++) {
          const index = (row - rows.first) * columns.count + column - columns.first;
          const cell = cells[index]!;
          const border = outerBorder(cell.look.border, area, { row, column });
          cells[index] = { ...cell, look: { ...cell.look, border }, isCovered: true };
        }
      }
      const merged = cellWith(firstCell, this.#viewport.boxIn(region, area));
      cells.push({ ...merged, look: { ...merged.look, border: null } });
    }
    return cells;
  }

  #drawDamages(): void {
    if (!this.#hasItsSize) {
      this.#size = this.#viewport.size;
      this.#pen.resize();
      this.#over.resize(this.#looks);
    }
    for (const damage of this.#damages) this.#move(damage);

    const cells = this.#cells.values();
    for (const { region, box } of this.#damages) {
      this.#pen.clipped(box, () => {
        if (region.holds === "cells") this.#drawCells(box, cells.next().value ?? []);
        else this.#drawHeader(region, box);
      });
    }

    this.#drawn = { left: this.#viewport.scrollLeft, top: this.#viewport.scrollTop };
    this.#areCellsOld = false;
  }

  /** The canvases keep their size and their picture until there's an answer for a new one. */
  get #hasItsSize(): boolean {
    const { width, height, pixelRatio } = this.#viewport;
    const size = this.#size;
    return size.width === width && size.height === height && size.pixelRatio === pixelRatio;
  }

  #damagesSinceDrawn(): Damage[] {
    const { scrollLeft, scrollTop } = this.#viewport;
    const drawn = this.#areCellsOld || !this.#hasItsSize ? null : this.#drawn;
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
      return [{ region, box: withNeighbours(strip, box), movedRight, movedDown }];
    });
  }

  /** Moves the picture that is there, so that only the new strip needs drawing. */
  #move({ region, movedRight, movedDown }: Damage): void {
    if (movedRight === 0 && movedDown === 0) return;

    const { paint } = this.#pen;
    const box = this.#viewport.pixelBox(region.box);
    const right = this.#viewport.pixels(movedRight);
    const down = this.#viewport.pixels(movedDown);
    const left = box.x + Math.max(right, 0);
    const top = box.y + Math.max(down, 0);
    const width = box.width - Math.abs(right);
    const height = box.height - Math.abs(down);
    const from = [left - right, top - down, width, height] as const;
    paint.drawImage(paint.canvas, ...from, left, top, width, height);
  }

  /** All fills come first, then all lines, because a border lies on its neighbours' edges. */
  #drawCells(box: Box, cells: readonly PaintedCell[]): void {
    const { theme } = this.#looks;
    this.#pen.fill(box, theme.background);
    for (const cell of cells) {
      if (cell.isCovered) continue;
      if (cell.look.fill) this.#pen.fill(cell.box, cell.look.fill);
      else this.#pen.edges(cell.box, theme.line);
    }
    for (const cell of cells) this.#pen.border(cell.box, cell.look);
    for (const { box: cellBox, look, kind, text, isCovered } of cells) {
      if (isCovered || !hasRoomIn(box, cellBox)) continue;
      if (kind === KIND_WAITING) this.#drawWaiting(cellBox);
      else if (look.isWrapped && kind === KIND_TEXT) {
        this.#pen.wrappedText(text, cellBox, look, alignOf(kind));
      } else if (text !== "") this.#pen.text(text, cellBox, look, alignOf(kind));
    }
  }

  #drawHeader(region: Region, box: Box): void {
    const { theme } = this.#looks;
    const look = { ...this.#looks.of("{}"), color: theme.headerText, vertical: "middle" } as const;
    this.#pen.fill(box, theme.headerBackground);
    if (region.holds === "corner") return this.#pen.edges(region.box, theme.line);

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
      this.#pen.edges(header, theme.line);
      if (!hasRoomIn(box, header)) continue;
      this.#pen.text(areRows ? String(line + 1) : columnName(line), header, look, "center");
    }
  }

  #drawWaiting({ x, y, width, height }: Box): void {
    this.#pen.fill(
      { x: x + TEXT_INSET, y: y + height / 3, width: width / 2, height: height / 3 },
      this.#looks.theme.line,
    );
  }
}

/**
 * One pixel more on each side, as far as there is any: a cell's upper and left border lie on the
 * last pixel of its neighbour.
 */
function withNeighbours(strip: Box, { x, y, width, height }: Box): Box {
  const left = Math.max(strip.x - 1, x);
  const top = Math.max(strip.y - 1, y);
  return {
    x: left,
    y: top,
    width: Math.min(strip.x + strip.width + 1, x + width) - left,
    height: Math.min(strip.y + strip.height + 1, y + height) - top,
  };
}

/** Of a neighbour, a strip shows only one pixel, and no text lies there. */
function hasRoomIn(box: Box, cell: Box): boolean {
  return (
    cell.y + cell.height > box.y + 1 &&
    cell.y < box.y + box.height - 1 &&
    cell.x + cell.width > box.x + 1 &&
    cell.x < box.x + box.width - 1
  );
}

/** Files keep a merged cell's borders in the cells at its edges, and the inner ones don't show. */
function outerBorder(
  border: PaintedBorder | null,
  { first, last }: Area,
  { row, column }: Cell,
): PaintedBorder | null {
  if (!border) return null;
  const { top, right, bottom, left } = border;
  return {
    ...(top && row === first.row && { top }),
    ...(right && column === last.column && { right }),
    ...(bottom && row === last.row && { bottom }),
    ...(left && column === first.column && { left }),
  };
}

function alignOf(kind: number): HorizontalPlace {
  if (kind === KIND_NUMBER) return "right";
  return kind === KIND_BOOLEAN || kind === KIND_ERROR ? "center" : "left";
}
