import type { Pen } from "#grid/paint/pen";
import type { Theme } from "#grid/paint/theme";
import { type Area, areaBetween, contains, isOneCell } from "#grid/selection";
import { type Cell, type Draft, type GridState, typingIn } from "#grid/state";
import type { Box, Region, Viewport } from "#grid/viewport";

const TEXT_INSET = 5;
const OUTLINE_WIDTH = 2;
/** Beyond a pane, so that an outline that goes on there isn't seen to end. */
const MARGIN = 100;

/** What lies over the cells: texts that wait for their answer, and the selection. */
export class OverPainter {
  readonly #pen: Pen;
  readonly #viewport: Viewport;
  readonly #theme: Theme;

  constructor(pen: Pen, viewport: Viewport, theme: Theme) {
    this.#pen = pen;
    this.#viewport = viewport;
    this.#theme = theme;
  }

  draw(state: GridState): void {
    const { sheetId, draft, next, sending } = state;
    this.#pen.clear();
    for (const entry of draft && next ? [...sending, draft] : sending) {
      if (entry.sheetId === sheetId) this.#drawEntry(entry);
    }
    this.#drawSelection(state);
  }

  /** What somebody has entered is seen at once, also when its answer takes longer. */
  #drawEntry({ cell, text }: Draft): void {
    // A cell under a header or a frozen pane must not shine through.
    const pane = this.#viewport.paneOf(cell);
    if (!pane) return;

    const { background, fontSize, fontFamily, text: color } = this.#theme;
    const { paint } = this.#pen;
    const box = this.#viewport.boxOf(cell);
    this.#pen.clipped(pane, () => {
      this.#pen.fill({ ...box, width: box.width - 1, height: box.height - 1 }, background);
      paint.font = `${fontSize}px ${fontFamily}`;
      paint.fillStyle = color;
      const left = this.#viewport.pixels(box.x + TEXT_INSET);
      paint.fillText(text, left, this.#pen.baselineIn(box, { fontSize, vertical: "bottom" }));
    });
  }

  #drawSelection(state: GridState): void {
    const { selection, draft } = typingIn(state);
    const isOne = isOneCell(selection);
    // The field has a border of its own.
    if (isOne && draft && !state.next) return;

    const areas = selection.areas.map((area) => this.#viewport.onSheet(area));
    for (const region of this.#viewport.regions()) {
      if (region.holds === "corner") continue;
      this.#pen.clipped(region.box, () => {
        for (const area of areas) {
          if (region.holds !== "cells") this.#markHeader(region, area);
          else if (isOne) this.#drawOutline(region, area);
          else this.#drawArea(region, area, selection.activeCell);
        }
      });
    }
  }

  /** The active cell stays without a fill, so that one sees where typing goes. */
  #drawArea(region: Region, area: Area, activeCell: Cell): void {
    const { paint } = this.#pen;
    const { x, y, width, height } = this.#inSight(region, area);
    paint.fillStyle = this.#theme.selectionFill;
    paint.beginPath();
    paint.rect(x, y, width, height);
    if (contains(area, activeCell)) {
      const cell = this.#inSight(region, areaBetween(activeCell, activeCell, null));
      paint.rect(cell.x, cell.y, cell.width, cell.height);
    }
    paint.fill("evenodd");
    this.#drawOutline(region, area);
  }

  #drawOutline(region: Region, area: Area): void {
    const { paint } = this.#pen;
    const { x, y, width, height } = this.#inSight(region, area);
    paint.strokeStyle = this.#theme.selectionBorder;
    paint.lineWidth = this.#viewport.pixels(OUTLINE_WIDTH);
    paint.strokeRect(x, y, width, height);
  }

  #markHeader(region: Region, area: Area): void {
    const { box, holds } = region;
    const marked = this.#viewport.boxIn(region, area);
    const line =
      holds === "rowNumbers"
        ? { ...marked, x: box.x, width: box.width }
        : { ...marked, y: box.y, height: box.height };
    this.#pen.fill(line, this.#theme.selectionFill);
  }

  /** In device pixels. A canvas draws no outline of a million rows, so it ends nearby. */
  #inSight(region: Region, area: Area): Box {
    const { x, y, width, height } = this.#viewport.boxIn(region, area);
    const { box } = region;
    const left = Math.max(x, box.x - MARGIN);
    const top = Math.max(y, box.y - MARGIN);
    const right = Math.min(x + width, box.x + box.width + MARGIN);
    const bottom = Math.min(y + height, box.y + box.height + MARGIN);
    return this.#viewport.pixelBox({
      x: left,
      y: top,
      width: Math.max(right - left, 0),
      height: Math.max(bottom - top, 0),
    });
  }
}
