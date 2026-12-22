// The freeze bars' handles, in their own chunk (see lazy-ui.ts): a grip on
// the row header where the frozen rows end and one on the column header where
// the frozen columns end, at the headers' edges while nothing is frozen, as
// Google Sheets has them. A drag shows where the freeze lands and what it
// freezes, and the drop freezes there as View › Freeze Panes does. Each grip
// is a separator the keyboard and screen readers reach: the arrows freeze a
// row or column more or less, Home unfreezes and End freezes all that fit.

import { cellPadding } from "./canvas-paint.js";
import { h } from "./dom.js";
import type { GeometryLayoutController } from "./geometry-layout-controller.js";
import { TAP_SLOP } from "./grid-constants.js";
import type { Theme } from "./types/render.js";

/** What the freeze bars need from the grid. */
export interface FreezeBarsHost {
  readonly viewport: HTMLElement;
  readonly scroller: HTMLElement;
  readonly geometry: GeometryLayoutController;
  /** The grid's focus target, where Enter and Escape on a grip return. */
  readonly grid: HTMLElement;
  theme(): Theme;
  /** Whether the sheet can freeze: not over a split or a dashboard, nor in a read-only grid. */
  canFreeze(): boolean;
  setFrozen(rows: number, cols: number): void;
}

type Axis = "rows" | "columns";

/** Room the frozen panes leave the body: one row or column of the theme's size. */
const BODY_ROOM_COLUMNS = 64;
/** How far past the line a finger grabs a grip, as grid.css sizes its target: the rest is the header's. */
const TOUCH_REACH = 12;
/** The gap between the drag's dashed line and its tip. */
const TIP_GAP = 4;
/** A row tip's inset from the grid's edge: the row header's padding, as its numbers have. */
const ROW_TIP_INSET = cellPadding(1);

/**
 * The two grips and, while one is dragged, its dashed line and tip. A grip
 * sits on the far side of its boundary, so the last frozen row or column
 * keeps the resize grip on its own side.
 */
export class FreezeBars {
  private readonly grips: Record<Axis, HTMLDivElement>;
  private readonly line: HTMLDivElement;
  private readonly tip: HTMLDivElement;
  private readonly abort = new AbortController();
  /**
   * Where each grip is and the count it shows, so a sync on the render path
   * writes the DOM only when they change and reads no layout; NaN while hidden.
   */
  private readonly placed: Record<Axis, Float64Array> = {
    rows: new Float64Array(3).fill(Number.NaN),
    columns: new Float64Array(3).fill(Number.NaN),
  };

  constructor(private readonly host: FreezeBarsHost) {
    this.grips = { rows: this.create_grip("rows"), columns: this.create_grip("columns") };
    this.line = h("div", { class: "sheetwrite-freeze-line", "aria-hidden": "true", hidden: true });
    this.tip = h("div", {
      class: "sheetwrite-tooltip sheetwrite-freeze-tip",
      "aria-hidden": "true",
      hidden: true,
    });
    host.viewport.append(this.line, this.tip);
  }

  /** Place the grips at the active sheet's freeze, or hide them where it cannot freeze. */
  sync(): void {
    const can_freeze = this.host.canFreeze();
    this.sync_axis("rows", can_freeze);
    this.sync_axis("columns", can_freeze);
  }

  private sync_axis(axis: Axis, can_freeze: boolean): void {
    const grip = this.grips[axis];
    const placed = this.placed[axis];
    if (!can_freeze) {
      if (!grip.hidden) placed.fill(Number.NaN);
      grip.hidden = true;
      return;
    }
    const count = this.frozen(axis);
    const theme = this.host.theme();
    // Its place along the edge, and its length: the header's width or height.
    const at = theme.headerHeight + theme.rowHeaderWidth + this.edge(axis, count);
    const length = axis === "rows" ? theme.rowHeaderWidth : theme.headerHeight;
    if (placed[0] === count && placed[1] === at && placed[2] === length) return;
    placed[0] = count;
    placed[1] = at;
    placed[2] = length;
    grip.hidden = false;
    this.place_grip(axis, count);
    write_value(grip, axis, count);
  }

  /** Put a grip at the edge of `count` frozen rows or columns. */
  private place_grip(axis: Axis, count: number): void {
    const grip = this.grips[axis];
    const box = this.grip_box(axis, count);
    grip.style.left = `${box.left}px`;
    grip.style.top = `${box.top}px`;
    grip.style.width = `${box.width}px`;
    grip.style.height = `${box.height}px`;
  }

  destroy(): void {
    this.abort.abort();
    this.grips.rows.remove();
    this.grips.columns.remove();
    this.line.remove();
    this.tip.remove();
  }

  private create_grip(axis: Axis): HTMLDivElement {
    const grip = h("div", {
      class: "sheetwrite-freeze-grip",
      "data-axis": axis,
      role: "separator",
      tabIndex: 0,
      "aria-orientation": axis === "rows" ? "horizontal" : "vertical",
      "aria-label": axis === "rows" ? "Frozen rows" : "Frozen columns",
      "aria-valuemin": "0",
      hidden: true,
    });
    const signal = this.abort.signal;
    grip.addEventListener("pointerdown", (event) => this.start_drag(event, axis), { signal });
    grip.addEventListener("keydown", (event) => this.on_key(event, axis), { signal });
    // How far it can go depends on the window's size, so it is read when a screen reader can ask.
    grip.addEventListener("focus", () => write_max(grip, this.max(axis)), { signal });
    this.host.viewport.appendChild(grip);
    return grip;
  }

  private frozen(axis: Axis): number {
    const { geometry } = this.host;
    return axis === "rows" ? geometry.frozenRowCount() : geometry.frozenColumnCount();
  }

  /** The content offset where `count` frozen rows or columns end. */
  private edge(axis: Axis, count: number): number {
    const { geometry } = this.host;
    if (axis === "rows") return geometry.rowOffset(count);
    const columns = geometry.columnIndices;
    const column = columns[count];
    if (column !== undefined) return geometry.columnLeft(column);
    const last = columns[columns.length - 1];
    return last === undefined ? 0 : geometry.columnLeft(last) + geometry.columnWidth(last);
  }

  /** The most rows or columns that freeze and leave the body room to show and scroll. */
  private max(axis: Axis): number {
    const { geometry, scroller } = this.host;
    const theme = this.host.theme();
    const room =
      axis === "rows"
        ? scroller.clientHeight - theme.headerHeight - theme.rowHeight
        : scroller.clientWidth - theme.rowHeaderWidth - BODY_ROOM_COLUMNS;
    const count = axis === "rows" ? geometry.rowCount : geometry.columnIndices.length;
    let low = 0;
    let high = Math.max(0, count - 1);
    while (low < high) {
      const middle = Math.ceil((low + high) / 2);
      if (this.edge(axis, middle) <= room) low = middle;
      else high = middle - 1;
    }
    return low;
  }

  /** The count whose edge is nearest content offset `offset`, within what can freeze. */
  private nearest(axis: Axis, offset: number): number {
    const max = this.max(axis);
    let low = 0;
    let high = max;
    while (low < high) {
      const middle = Math.ceil((low + high) / 2);
      if (this.edge(axis, middle) <= offset) low = middle;
      else high = middle - 1;
    }
    if (low < max && this.edge(axis, low + 1) - offset < offset - this.edge(axis, low)) low += 1;
    return low;
  }

  /** The grip's box in viewport pixels, mirrored on a right-to-left sheet. */
  private grip_box(
    axis: Axis,
    count: number,
  ): { left: number; top: number; width: number; height: number } {
    const { geometry, viewport } = this.host;
    const theme = this.host.theme();
    const edge = this.edge(axis, count);
    // Only a right-to-left sheet reads the viewport's width, to mirror the box.
    const mirror = (x: number, w: number): number =>
      geometry.rightToLeft ? geometry.mirrorX(x, w, viewport.clientWidth) : x;
    if (axis === "rows") {
      const left = mirror(0, theme.rowHeaderWidth);
      return { left, top: theme.headerHeight + edge, width: theme.rowHeaderWidth, height: 0 };
    }
    return {
      left: mirror(theme.rowHeaderWidth + edge, 0),
      top: 0,
      width: 0,
      height: theme.headerHeight,
    };
  }

  /** The content offset under a client point on `axis`. */
  private offset_at(axis: Axis, event: PointerEvent): number {
    const { geometry, viewport } = this.host;
    const theme = this.host.theme();
    const box = viewport.getBoundingClientRect();
    return axis === "rows"
      ? event.clientY - box.top - theme.headerHeight
      : geometry.viewportX(event.clientX, box) - theme.rowHeaderWidth;
  }

  private start_drag(event: PointerEvent, axis: Axis): void {
    if (event.button !== 0) return;
    const is_touch = event.pointerType === "touch";
    // The browser moves a touch near the line onto the grip, the nearest
    // control: from the frozen side, where the last frozen row's or column's
    // resize grip is, and from the row numbers or column letters past the
    // strip. A press there goes on to the grid.
    const past = this.offset_at(axis, event) - this.edge(axis, this.frozen(axis));
    if (past < 0 || (is_touch && past > TOUCH_REACH)) {
      this.press_grid(event);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const grip = this.grips[axis];
    grip.setPointerCapture(event.pointerId);
    const start = this.frozen(axis);
    let count = start;
    // A finger drags once it has moved further than a tap: a tap on the
    // strip selects the row or column under it.
    let is_dragging = false;
    const drag = (): void => {
      is_dragging = true;
      grip.dataset.active = "";
      write_max(grip, this.max(axis));
      this.preview(axis, count, false);
    };
    if (!is_touch) drag();

    const move = (moved: PointerEvent): void => {
      if (!is_dragging) {
        const travel = Math.hypot(moved.clientX - event.clientX, moved.clientY - event.clientY);
        if (travel <= TAP_SLOP) return;
        drag();
      }
      const next = this.nearest(axis, this.offset_at(axis, moved));
      if (next === count) return;
      const is_freezing_more = next > count;
      count = next;
      this.preview(axis, count, is_freezing_more);
    };
    const end = (drop: boolean): void => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", on_up);
      grip.removeEventListener("pointercancel", on_cancel);
      grip.removeEventListener("keydown", on_escape, true);
      delete grip.dataset.active;
      this.line.hidden = true;
      this.tip.hidden = true;
      this.placed[axis].fill(Number.NaN);
      if (drop && count !== start) this.freeze(axis, count);
      else this.sync();
    };
    const on_up = (lifted: PointerEvent): void => {
      end(true);
      if (is_dragging) return;
      this.press_grid(event);
      this.host.scroller.dispatchEvent(new PointerEvent("pointerup", lifted));
    };
    const on_cancel = (): void => end(false);
    // Escape during a drag puts the freeze back, as Escape ends a drag elsewhere in the grid.
    const on_escape = (key: KeyboardEvent): void => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      grip.releasePointerCapture(event.pointerId);
      end(false);
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", on_up);
    grip.addEventListener("pointercancel", on_cancel);
    grip.addEventListener("keydown", on_escape, true);
  }

  /** Hand a press on the grip to the grid under it, which keeps the focus where it was. */
  private press_grid(event: PointerEvent): void {
    event.preventDefault();
    this.host.scroller.dispatchEvent(new PointerEvent("pointerdown", event));
  }

  /**
   * Show a drag's dashed line and its tip at `count`, and move the grip there.
   * `is_freezing_more` says the drag's last step froze more, moving down or on.
   */
  private preview(axis: Axis, count: number, is_freezing_more: boolean): void {
    const { geometry, scroller, viewport } = this.host;
    const theme = this.host.theme();
    const grip = this.grips[axis];
    const box = this.grip_box(axis, count);
    this.place_grip(axis, count);
    write_value(grip, axis, count);

    const line = this.line;
    line.dataset.axis = axis;
    line.hidden = false;
    line.style.left = `${axis === "rows" ? geometry.mirrorX(0, scroller.clientWidth, viewport.clientWidth) : box.left}px`;
    line.style.top = `${box.top}px`;
    line.style.width = axis === "rows" ? `${scroller.clientWidth}px` : "";
    line.style.height = axis === "columns" ? `${scroller.clientHeight}px` : "";

    // The tip stays on the headers, clear of the cells: in the column header
    // beside a column line, and in the row header beside a row line, in two
    // short lines; a row header too narrow for them puts it on the column header.
    const tip = this.tip;
    tip.textContent = tip_text(axis, count);
    tip.hidden = false;
    tip.dataset.axis = axis;
    tip.style.width = "";
    const width = viewport.clientWidth;
    const row_tip_width = theme.rowHeaderWidth - ROW_TIP_INSET;
    let left: number;
    let top: number;
    if (axis === "columns" || tip.offsetWidth > row_tip_width) {
      tip.dataset.axis = "columns";
      const x =
        axis === "columns" ? theme.rowHeaderWidth + this.edge(axis, count) : theme.rowHeaderWidth;
      const after = x + TIP_GAP + tip.offsetWidth <= scroller.clientWidth;
      const layout_left = after ? x + TIP_GAP : x - TIP_GAP - tip.offsetWidth;
      left = geometry.mirrorX(layout_left, tip.offsetWidth, width);
      top = Math.max(0, (theme.headerHeight - tip.offsetHeight) / 2);
    } else {
      // On the side the pointer comes from, so the row numbers it moves
      // toward stay readable: above the line while the drag freezes more.
      tip.style.width = `${row_tip_width}px`;
      const above = box.top - TIP_GAP - tip.offsetHeight;
      const below = box.top + TIP_GAP;
      const fits_above = above >= 0;
      const fits_below = below + tip.offsetHeight <= scroller.clientHeight;
      left = geometry.mirrorX(ROW_TIP_INSET, row_tip_width, width);
      top = fits_above && (is_freezing_more || !fits_below) ? above : below;
    }
    tip.style.left = `${left}px`;
    tip.style.top = `${top}px`;
  }

  private freeze(axis: Axis, count: number): void {
    const { geometry } = this.host;
    this.host.setFrozen(
      axis === "rows" ? count : geometry.frozenRowCount(),
      axis === "columns" ? count : geometry.frozenColumnCount(),
    );
  }

  private on_key(event: KeyboardEvent, axis: Axis): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const count = this.frozen(axis);
    const max = this.max(axis);
    // A column grip's arrows follow the screen, so they turn on a right-to-left sheet.
    const forward = this.host.geometry.rightToLeft ? "ArrowLeft" : "ArrowRight";
    const backward = this.host.geometry.rightToLeft ? "ArrowRight" : "ArrowLeft";
    const more = axis === "rows" ? "ArrowDown" : forward;
    const less = axis === "rows" ? "ArrowUp" : backward;
    let next: number;
    if (event.key === more) next = Math.min(max, count + 1);
    else if (event.key === less) next = Math.max(0, count - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = max;
    else if (event.key === "Enter" || event.key === "Escape") {
      event.preventDefault();
      this.host.grid.focus();
      return;
    } else return;
    event.preventDefault();
    event.stopPropagation();
    if (next !== count) this.freeze(axis, next);
    write_max(this.grips[axis], max);
  }
}

/** The drag tip's words; a row tip breaks before its count, for the narrow row header. */
function tip_text(axis: Axis, count: number): string {
  if (count === 0) return axis === "rows" ? "Unfreeze\nrows" : "Unfreeze columns";
  const noun =
    axis === "rows" ? (count === 1 ? "row" : "rows") : count === 1 ? "column" : "columns";
  return axis === "rows" ? `Freeze\n${count} ${noun}` : `Freeze ${count} ${noun}`;
}

/** The most a grip can freeze, for screen readers. */
function write_max(grip: HTMLElement, max: number): void {
  const now = Number(grip.getAttribute("aria-valuenow") ?? 0);
  grip.setAttribute("aria-valuemax", String(Math.max(now, max)));
}

/** A grip's value for screen readers: the count frozen. */
function write_value(grip: HTMLElement, axis: Axis, count: number): void {
  grip.setAttribute("aria-valuenow", String(count));
  const noun =
    axis === "rows" ? (count === 1 ? "row" : "rows") : count === 1 ? "column" : "columns";
  grip.setAttribute(
    "aria-valuetext",
    count === 0 ? `No ${noun} frozen` : `${count} ${noun} frozen`,
  );
}
