// The move grip, in its own chunk (see lazy-ui.ts): with whole rows or columns
// selected, six dots on their header that drag the block elsewhere. A line
// shows where it lands. The rest of the header keeps selecting by drag, and
// touch screens and the keyboard have the Move commands instead.

import { h } from "./dom.js";
import type { GeometryLayoutController } from "./geometry-layout-controller.js";
import {
  cutsMergedCell,
  draggableBlock,
  followLines,
  type HeldLines,
  holdLines,
  type LineAxis,
  type LineBlock,
  lineCount,
  type MoveLinesHost,
  moveBlock,
  shownBlock,
} from "./move-lines.js";
import type { DocumentOp } from "./types/document.js";
import type { Theme } from "./types/render.js";

export interface MoveGripsHost {
  readonly viewport: HTMLElement;
  readonly scroller: HTMLElement;
  readonly geometry: GeometryLayoutController;
  theme(): Theme;
  readonly lines: MoveLinesHost;
  /** Whether rows and columns can be dragged now: not in a read-only grid, nor while a cell is edited. */
  canDrag(): boolean;
}

/** The grip's box as grid.css draws it: across the header's text, and along it. */
const GRIP_WIDTH = 10;
const GRIP_LENGTH = 16;
/** The grip's distance from the header's edge, clear of a column's resize band. */
const GRIP_INSET = 6;
/** The scroll speed just outside the cells, in px a second, its gain for each px further out, and its most. */
const SCROLL_START = 120;
const SCROLL_GAIN = 12;
const SCROLL_MOST = 1600;
/** The longest frame a scroll step covers, so a stalled page doesn't jump. */
const LONGEST_FRAME_MS = 50;

interface Drag {
  held: HeldLines;
  /** The held lines as they show now. */
  block: LineBlock;
  readonly listeners: AbortController;
  clientX: number;
  clientY: number;
  /** Where a drop lands: before this position. */
  gap: number;
  frame: number;
  /** When the last scroll step ran; 0 while the pointer is over the cells. */
  scrolled_at: number;
}

export class MoveGrips {
  private readonly grip: HTMLDivElement;
  private readonly line: HTMLDivElement;
  private drag: Drag | null = null;
  private placed = "";
  private content_top = 0;
  private scroll_left = 0;

  constructor(private readonly host: MoveGripsHost) {
    // The Move commands and keys do the same, so assistive technology skips the grip.
    this.grip = h("div", {
      class: "sheetwrite-move-grip",
      "aria-hidden": "true",
      title: "Drag to move",
      hidden: true,
    });
    this.line = h("div", { class: "sheetwrite-move-line", "aria-hidden": "true", hidden: true });
    this.grip.addEventListener("pointerdown", (event) => this.start_drag(event));
    host.viewport.append(this.line, this.grip);
  }

  destroy(): void {
    this.end_drag(false);
    this.grip.remove();
    this.line.remove();
  }

  /** Put the grip on the selected block's header in the frame painted at this scroll. */
  place(content_top: number, scroll_left: number): void {
    this.content_top = content_top;
    this.scroll_left = scroll_left;
    // A dragged grip keeps the pointer, so it stays where it was pressed.
    if (this.drag !== null) return;

    const block = this.selected();
    const at = block === null ? null : this.grip_place(block);
    this.grip.hidden = at === null;
    if (block === null || at === null) return;

    const { geometry, viewport } = this.host;
    const width = block.axis === "rows" ? GRIP_WIDTH : GRIP_LENGTH;
    // Only a right-to-left sheet reads the viewport's width, to mirror the box.
    const left = geometry.rightToLeft ? geometry.mirrorX(at.x, width, viewport.clientWidth) : at.x;
    const color = this.host.theme().headerFg;
    const placed = `${block.axis} ${left} ${at.y} ${color}`;
    if (placed === this.placed) return;

    this.placed = placed;
    this.grip.dataset.axis = block.axis;
    this.grip.style.left = `${left}px`;
    this.grip.style.top = `${at.y}px`;
    this.grip.style.color = color;
  }

  /**
   * Keep a drag on its rows or columns after an edit, someone else's or one
   * of ours, and draw the line anew; without them the drag ends.
   */
  follow(patches: readonly DocumentOp[]): void {
    const { drag } = this;
    if (drag === null) return;

    const held = followLines(drag.held, patches);
    const block = held && this.shown(held);
    if (held === null || block === null) {
      this.end_drag(false);
      return;
    }
    drag.held = held;
    drag.block = block;
    this.preview(drag);
  }

  private selected(): LineBlock | null {
    return this.host.canDrag() ? draggableBlock(this.host.lines) : null;
  }

  private shown(held: HeldLines): LineBlock | null {
    return this.host.canDrag() ? shownBlock(this.host.lines, held) : null;
  }

  /** The grip's layout place: on the block's first row in view, or at its first edge in view. */
  private grip_place({ axis, first, last }: LineBlock): { x: number; y: number } | null {
    const { geometry } = this.host;
    const theme = this.host.theme();
    if (axis === "rows") {
      const body = theme.headerHeight + geometry.frozenHeight();
      let row = first;
      let top = geometry.screenRowTop(row, this.content_top);
      if (row >= geometry.frozenRowCount() && top < body) {
        row = Math.max(first, geometry.rowAtOffset(this.content_top + geometry.frozenHeight()));
        top = geometry.screenRowTop(row, this.content_top);
        if (top < body && row < last) {
          row += 1;
          top = geometry.screenRowTop(row, this.content_top);
        }
        if (row > last || top + geometry.rowHeight(row) / 2 < body) return null;
      }
      return {
        x: theme.rowHeaderWidth - GRIP_WIDTH,
        y: top + (geometry.rowHeight(row) - GRIP_LENGTH) / 2,
      };
    }

    const columns = geometry.columnIndices;
    const first_column = columns[first];
    const last_column = columns[last];
    if (first_column === undefined || last_column === undefined) return null;

    let left = geometry.screenColumnLeft(first_column, this.scroll_left);
    if (first >= geometry.frozenColumnCount()) {
      left = Math.max(left, theme.rowHeaderWidth + geometry.frozenWidth());
    }
    const right =
      geometry.screenColumnLeft(last_column, this.scroll_left) + geometry.columnWidth(last_column);
    if (left + 2 * GRIP_INSET + GRIP_LENGTH > right) return null;
    return { x: left + GRIP_INSET, y: (theme.headerHeight - GRIP_WIDTH) / 2 };
  }

  private start_drag(event: PointerEvent): void {
    const block = this.selected();
    if (event.button !== 0 || block === null) return;
    event.preventDefault();
    event.stopPropagation();
    // A second pointer, such as a pen beside a mouse, leaves the running drag alone.
    if (this.drag !== null) return;

    const { grip } = this;
    grip.setPointerCapture(event.pointerId);
    grip.dataset.active = "";
    const listeners = new AbortController();
    const { signal } = listeners;
    this.drag = {
      held: holdLines(this.host.lines, block),
      block,
      listeners,
      clientX: event.clientX,
      clientY: event.clientY,
      gap: block.first,
      frame: 0,
      scrolled_at: 0,
    };

    grip.addEventListener("pointermove", (moved) => this.drag_to(moved), { signal });
    grip.addEventListener("pointerup", () => this.end_drag(true), { signal });
    grip.addEventListener("pointercancel", () => this.end_drag(false), { signal });
    grip.addEventListener("lostpointercapture", () => this.end_drag(false), { signal });
    // The grid keeps the focus, so Escape is caught on its way there.
    grip.ownerDocument.addEventListener(
      "keydown",
      (key) => {
        if (key.key !== "Escape") return;
        key.preventDefault();
        key.stopPropagation();
        this.end_drag(false);
      },
      { signal, capture: true },
    );
  }

  private drag_to(event: PointerEvent): void {
    const { drag } = this;
    if (drag === null) return;
    drag.clientX = event.clientX;
    drag.clientY = event.clientY;

    this.preview(drag);
    if (drag.frame === 0 && this.outside(drag) !== 0) {
      drag.frame = requestAnimationFrame((now) => this.scroll_step(now));
    }
  }

  private end_drag(is_drop: boolean): void {
    const { drag } = this;
    if (drag === null) return;
    this.drag = null;
    drag.listeners.abort();
    cancelAnimationFrame(drag.frame);
    delete this.grip.dataset.active;
    this.line.hidden = true;

    const block = is_drop ? this.shown(drag.held) : null;
    if (block !== null) moveBlock(this.host.lines, block, drag.gap);
    this.place(this.content_top, this.scroll_left);
  }

  /** The pointer's place along `axis` in the viewport's layout, and the cells' extent there. */
  private pointer(drag: Drag): { at: number; start: number; end: number } {
    const { geometry, scroller, viewport } = this.host;
    const theme = this.host.theme();
    const box = viewport.getBoundingClientRect();
    return drag.block.axis === "rows"
      ? { at: drag.clientY - box.top, start: theme.headerHeight, end: scroller.clientHeight }
      : {
          at: geometry.viewportX(drag.clientX, box),
          start: theme.rowHeaderWidth,
          end: scroller.clientWidth,
        };
  }

  /** How far the pointer is outside the cells: negative before them, positive past them. */
  private outside(drag: Drag): number {
    const { at, start, end } = this.pointer(drag);
    return at < start ? at - start : Math.max(0, at - end);
  }

  /** Find the gap nearest the pointer and draw the line there; none at the block's own place. */
  private preview(drag: Drag): void {
    const { geometry, scroller, viewport } = this.host;
    const { axis, first, last } = drag.block;
    const { at, start, end } = this.pointer(drag);
    const frozen = axis === "rows" ? geometry.frozenHeight() : geometry.frozenWidth();
    // Before the cells the block lands at the scrolling pane's edge, not among the frozen lines.
    const screen = at < start ? start + frozen : Math.min(at, end - 1);
    const { gap, offset } = this.nearest_gap(axis, screen);
    drag.gap = gap;

    const { line } = this;
    line.hidden = (gap >= first && gap <= last + 1) || cutsMergedCell(this.host.lines, drag.block);
    if (line.hidden) return;

    const place = Math.max(start, Math.min(end, screen + offset));
    line.dataset.axis = axis;
    line.style.left = `${geometry.mirrorX(
      axis === "rows" ? 0 : place,
      axis === "rows" ? scroller.clientWidth : 0,
      viewport.clientWidth,
    )}px`;
    line.style.top = `${axis === "rows" ? place : 0}px`;
    line.style.width = axis === "rows" ? `${scroller.clientWidth}px` : "";
    line.style.height = axis === "rows" ? "" : `${scroller.clientHeight}px`;
  }

  /** The gap nearest layout place `screen`, and how far its edge is from there. */
  private nearest_gap(axis: LineAxis, screen: number): { gap: number; offset: number } {
    const { geometry, scroller } = this.host;
    if (axis === "rows") {
      const content = geometry.pointerContentY(screen, scroller.scrollTop);
      const row = Math.min(lineCount(geometry, axis) - 1, geometry.rowAtOffset(content));
      const top = geometry.rowOffset(row);
      const height = geometry.rowHeight(row);
      return content < top + height / 2
        ? { gap: row, offset: top - content }
        : { gap: row + 1, offset: top + height - content };
    }

    const content = geometry.pointerContentX(screen, geometry.scrollLeftOf(scroller));
    const at = geometry.columnAtX(content);
    const column = at === -1 ? geometry.lastColumn() : at;
    const position = geometry.columnIndices.indexOf(column);
    const left = geometry.columnLeft(column);
    const width = geometry.columnWidth(column);
    return content < left + width / 2
      ? { gap: position, offset: left - content }
      : { gap: position + 1, offset: left + width - content };
  }

  /** Scroll on while the pointer is outside the cells, faster the further out it is. */
  private scroll_step(now: number): void {
    const { drag } = this;
    if (drag === null) return;
    const outside = this.outside(drag);
    if (outside === 0) {
      drag.frame = 0;
      drag.scrolled_at = 0;
      return;
    }

    const elapsed = drag.scrolled_at === 0 ? 0 : Math.min(LONGEST_FRAME_MS, now - drag.scrolled_at);
    drag.scrolled_at = now;
    const speed = Math.min(SCROLL_MOST, SCROLL_START + SCROLL_GAIN * Math.abs(outside));
    if (elapsed > 0) {
      this.scroll_by(drag.block.axis, Math.sign(outside) * Math.max(1, (speed * elapsed) / 1000));
      this.preview(drag);
    }
    drag.frame = requestAnimationFrame((next) => this.scroll_step(next));
  }

  private scroll_by(axis: LineAxis, distance: number): void {
    const { geometry, scroller } = this.host;
    if (axis === "columns") {
      geometry.setScrollLeft(scroller, geometry.scrollLeftOf(scroller) + distance);
      return;
    }

    // A very tall sheet scrolls many rows for each px, so a step is at least one px there.
    const from = scroller.scrollTop;
    const step = geometry.toScroll(geometry.toContent(from) + distance) - from;
    scroller.scrollTop = from + Math.sign(distance) * Math.max(1, Math.abs(step));
  }
}
