import type { Pen } from "#grid/paint/pen";
import type { Look, Looks } from "#grid/paint/theme";
import { type Area, contains, isOneCell } from "#grid/selection";
import { type Cell, type GridState, typingIn } from "#grid/state";
import type { Box, Region, Viewport } from "#grid/viewport";

const OUTLINE_WIDTH = 2;
/** Beyond a pane, so that an outline that goes on there isn't seen to end. */
const MARGIN = 100;

/** A text that is entered and has no answer yet, in the look of its cell. */
export interface WaitingText {
  readonly cell: Cell;
  readonly text: string;
  readonly look: Look;
  /** The cell with all that is merged with it. */
  readonly block: Area;
}

/** What lies over the cells: texts that wait for their answer, and the selection. */
export class OverPainter {
  readonly #pen: Pen;
  readonly #viewport: Viewport;
  #looks: Looks;

  constructor(pen: Pen, viewport: Viewport, looks: Looks) {
    this.#pen = pen;
    this.#viewport = viewport;
    this.#looks = looks;
  }

  resize(looks: Looks): void {
    this.#looks = looks;
    this.#pen.resize();
  }

  draw(state: GridState, waiting: readonly WaitingText[]): void {
    this.#pen.clear();
    for (const entry of waiting) this.#drawWaiting(entry);
    this.#drawSelection(state);
  }

  /**
   * What somebody has entered is seen at once, also when its answer takes longer. As the cells, it's
   * drawn in each pane for itself, because frozen lines can cut through a merged cell.
   */
  #drawWaiting({ text, look, block }: WaitingText): void {
    const { background } = this.#looks.theme;
    for (const region of this.#viewport.regions()) {
      if (region.holds !== "cells") continue;
      const box = this.#viewport.boxIn(region, block);
      this.#pen.clipped(region.box, () => {
        const inside = { ...box, width: box.width - 1, height: box.height - 1 };
        this.#pen.fill(inside, look.fill ?? background);
        this.#pen.text(text, box, look, "left");
      });
    }
  }

  #drawSelection(state: GridState): void {
    const { selection, draft } = typingIn(state);
    const isOne = isOneCell(selection);
    // The field has a border of its own.
    if (isOne && draft && !state.next) return;

    const areas = selection.areas.map((area) => this.#viewport.withWholeLines(area));
    for (const region of this.#viewport.regions()) {
      if (region.holds === "corner") continue;
      this.#pen.clipped(region.box, () => {
        for (const area of areas) {
          if (region.holds !== "cells") this.#markHeader(region, area);
          else if (isOne) this.#drawOutline(region, area);
          else this.#drawArea(region, area, selection.activeBlock);
        }
      });
    }
  }

  /** The active cell stays without a fill, so that one sees where typing goes. */
  #drawArea(region: Region, area: Area, activeBlock: Area): void {
    const { paint } = this.#pen;
    const { x, y, width, height } = this.#inSight(region, area);
    paint.fillStyle = this.#looks.theme.selectionFill;
    paint.beginPath();
    paint.rect(x, y, width, height);
    if (contains(area, activeBlock.first)) {
      const cell = this.#inSight(region, activeBlock);
      paint.rect(cell.x, cell.y, cell.width, cell.height);
    }
    paint.fill("evenodd");
    this.#drawOutline(region, area);
  }

  #drawOutline(region: Region, area: Area): void {
    const { paint } = this.#pen;
    const { x, y, width, height } = this.#inSight(region, area);
    paint.strokeStyle = this.#looks.theme.selectionBorder;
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
    this.#pen.fill(line, this.#looks.theme.selectionFill);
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
