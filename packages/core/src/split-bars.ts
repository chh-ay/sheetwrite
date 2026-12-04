// Excel's split bars (View › Split), in their own chunk: the grid loads it
// the first time a sheet shows a split. The panes themselves are the grid's
// frozen-pane machinery; this chunk draws the bars between them, moves and
// removes them, and scrolls a split's top and left panes with the wheel.

import {
  type GeometryLayoutController,
  type PaneAxis,
  SPLIT_BAR_SIZE,
} from "./geometry-layout-controller.js";
import type { SheetSplit } from "./types/document.js";
import type { Theme } from "./types/render.js";

/** What the bars need from the grid. */
export interface SplitBarsHost {
  readonly viewport: HTMLElement;
  readonly scroller: HTMLElement;
  readonly geometry: GeometryLayoutController;
  theme(): Theme;
  /** Show a split on the active sheet, or remove it with null; see `GridImpl.set_split`. */
  setSplit(split: SheetSplit | null): void;
  scheduleRender(): void;
}

/** Where a split shows on the screen: the window's size and the scroller's offsets. */
export interface SplitWindow {
  readonly contentTop: number;
  readonly scrollLeft: number;
  readonly width: number;
  readonly height: number;
}

/**
 * Excel's View › Split at the active cell `cell`: the bars go above and left
 * of it, where the window shows it. A cell in the window's first row or
 * column, or past its last, splits only the other axis; the window's
 * top-left cell, or one outside the window both ways, splits it into four
 * equal panes.
 */
export function splitAtCell(
  geometry: GeometryLayoutController,
  theme: Theme,
  cell: { readonly row: number; readonly col: number },
  window: SplitWindow,
): SheetSplit {
  const y = geometry.screenRowTop(cell.row, window.contentTop);
  const x = geometry.screenColumnLeft(cell.col, window.scrollLeft);
  const splits_rows = y > theme.headerHeight && y < window.height - SPLIT_BAR_SIZE;
  const splits_columns = x > theme.rowHeaderWidth && x < window.width - SPLIT_BAR_SIZE;
  if (!splits_rows && !splits_columns) {
    return {
      x: Math.round((theme.rowHeaderWidth + window.width - SPLIT_BAR_SIZE) / 2),
      y: Math.round((theme.headerHeight + window.height - SPLIT_BAR_SIZE) / 2),
    };
  }
  return { x: splits_columns ? x : 0, y: splits_rows ? y : 0 };
}

/** A wheel's line, as browsers count `DOM_DELTA_LINE`, in CSS pixels. */
const WHEEL_LINE_PX = 16;

/**
 * The split bars over the active sheet's panes. A drag moves a bar, or both
 * where they cross; a drag to the window's edge or a double-click removes it,
 * as in Excel. Touch leaves the bars where they are: Excel's phone and
 * tablet apps have no Split command, so a split there only shows.
 */
export class SplitBars {
  private readonly row_bar: HTMLDivElement;
  private readonly column_bar: HTMLDivElement;
  private readonly abort = new AbortController();

  constructor(private readonly host: SplitBarsHost) {
    this.row_bar = this.create_bar("rows");
    this.column_bar = this.create_bar("columns");
    // Not passive: a wheel over a split's top or left pane scrolls that pane, not the scroller.
    host.scroller.addEventListener("wheel", this.on_wheel, {
      passive: false,
      signal: this.abort.signal,
    });
  }

  /** Place the bars where the active sheet's split is, or hide them without one. */
  sync(): void {
    const { geometry, scroller } = this.host;
    const theme = this.host.theme();
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    place_bar(this.row_bar, rows, theme.headerHeight, scroller.clientWidth, true);
    place_bar(this.column_bar, columns, theme.rowHeaderWidth, scroller.clientHeight, false);
  }

  destroy(): void {
    this.abort.abort();
    this.row_bar.remove();
    this.column_bar.remove();
  }

  private create_bar(axis: "rows" | "columns"): HTMLDivElement {
    const bar = document.createElement("div");
    bar.className = "sheetwrite-split-bar";
    bar.dataset.axis = axis;
    // View › Split is the keyboard's way to split; the bars are for the pointer.
    bar.setAttribute("aria-hidden", "true");
    bar.hidden = true;
    const signal = this.abort.signal;
    bar.addEventListener("pointerdown", (event) => this.start_drag(event, axis), { signal });
    bar.addEventListener("dblclick", (event) => this.remove(event, axis), { signal });
    this.host.viewport.appendChild(bar);
    return bar;
  }

  /** Whether a pointer on one bar also lies on the other, where they cross. */
  private on_both(event: MouseEvent, axis: "rows" | "columns"): boolean {
    const other = axis === "rows" ? this.column_bar : this.row_bar;
    if (other.hidden) return false;
    const box = other.getBoundingClientRect();
    return axis === "rows"
      ? event.clientX >= box.left && event.clientX < box.right
      : event.clientY >= box.top && event.clientY < box.bottom;
  }

  private start_drag(event: PointerEvent, axis: "rows" | "columns"): void {
    if (event.pointerType === "touch" || event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const both = this.on_both(event, axis);
    const bar = event.currentTarget;
    if (!(bar instanceof HTMLElement)) return;
    bar.setPointerCapture(event.pointerId);

    const move = (moved: PointerEvent): void => {
      const split = this.host.geometry.split();
      if (!split) return;
      const box = this.host.viewport.getBoundingClientRect();
      const next = { ...split };
      // The pointer holds the bar by its middle.
      if (axis === "rows" || both) next.y = moved.clientY - box.top - SPLIT_BAR_SIZE / 2;
      if (axis === "columns" || both) next.x = moved.clientX - box.left - SPLIT_BAR_SIZE / 2;
      this.host.setSplit(this.kept(next));
    };
    const end = (): void => {
      bar.removeEventListener("pointermove", move);
      bar.removeEventListener("pointerup", end);
      bar.removeEventListener("pointercancel", end);
    };
    bar.addEventListener("pointermove", move);
    bar.addEventListener("pointerup", end);
    bar.addEventListener("pointercancel", end);
  }

  /**
   * `split` with each bar kept inside the cells: one dragged onto the
   * headers or past the window's far edge goes, as in Excel, and the split
   * goes with its last bar.
   */
  private kept(split: SheetSplit): SheetSplit | null {
    const { scroller } = this.host;
    const theme = this.host.theme();
    const y = within(split.y, theme.headerHeight, scroller.clientHeight - SPLIT_BAR_SIZE);
    const x = within(split.x, theme.rowHeaderWidth, scroller.clientWidth - SPLIT_BAR_SIZE);
    return x === 0 && y === 0 ? null : { x, y };
  }

  /** A double-click removes the bar, or both where they cross, as in Excel. */
  private remove(event: MouseEvent, axis: "rows" | "columns"): void {
    const split = this.host.geometry.split();
    if (!split) return;
    event.preventDefault();
    const both = this.on_both(event, axis);
    const next = {
      x: axis === "columns" || both ? 0 : split.x,
      y: axis === "rows" || both ? 0 : split.y,
    };
    this.host.setSplit(next.x === 0 && next.y === 0 ? null : next);
  }

  private readonly on_wheel = (event: WheelEvent): void => {
    const { geometry, scroller, viewport } = this.host;
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    if (!rows.split && !columns.split) return;

    const theme = this.host.theme();
    const box = viewport.getBoundingClientRect();
    const y = event.clientY - box.top - theme.headerHeight;
    const x = event.clientX - box.left - theme.rowHeaderWidth;
    const over_top = rows.split && y >= 0 && y < rows.lead;
    const over_left = columns.split && x >= 0 && x < columns.lead;
    if (!over_top && !over_left) return;

    // Over a top or left pane the grid scrolls each axis itself: that pane's
    // own scroll on the axis it leads, and the scroller on the other one.
    event.preventDefault();
    const scale =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? WHEEL_LINE_PX
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? Math.max(rows.lead, columns.lead)
          : 1;
    // Shift turns a vertical wheel sideways, as browsers scroll.
    const sideways = event.shiftKey && event.deltaX === 0;
    const dy = (sideways ? 0 : event.deltaY) * scale;
    const dx = (sideways ? event.deltaY : event.deltaX) * scale;
    let moved = false;
    if (over_top) moved = geometry.scrollLeadRows(rows.leadScroll + dy) || moved;
    else if (dy !== 0) scroller.scrollTop += dy;
    if (over_left) moved = geometry.scrollLeadColumns(columns.leadScroll + dx) || moved;
    else if (dx !== 0) scroller.scrollLeft += dx;
    if (moved) this.host.scheduleRender();
  };
}

/** Show `bar` across the window at the boundary of `axis` when it is a split, else hide it. */
function place_bar(
  bar: HTMLDivElement,
  axis: PaneAxis,
  header: number,
  length: number,
  is_row_bar: boolean,
): void {
  bar.hidden = !axis.split;
  if (!axis.split) return;
  const offset = `${header + axis.lead}px`;
  const extent = `${Math.max(0, length)}px`;
  const size = `${SPLIT_BAR_SIZE}px`;
  bar.style.top = is_row_bar ? offset : "0";
  bar.style.left = is_row_bar ? "0" : offset;
  bar.style.width = is_row_bar ? extent : size;
  bar.style.height = is_row_bar ? size : extent;
}

/** `position` when the bar there lies between `start` and `end`, else 0 (no bar). */
function within(position: number, start: number, end: number): number {
  return position > start && position < end ? Math.round(position) : 0;
}
