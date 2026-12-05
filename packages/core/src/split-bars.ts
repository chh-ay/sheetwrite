// Excel's View › Split, in its own chunk: the grid loads it the first time a
// sheet shows a split or the command runs. The panes themselves are the
// grid's frozen-pane machinery (`PaneAxis`); this chunk splits and unsplits
// the window, draws the bars between the panes, moves and removes them,
// makes the pane a press lands in the active one, and scrolls a split's top
// and left panes with the wheel.

import {
  type GeometryLayoutController,
  type PaneAxis,
  SPLIT_BAR_SIZE,
  trailingScroll,
} from "./geometry-layout-controller.js";
import type { SheetSplit } from "./types/document.js";
import type { Theme } from "./types/render.js";

/**
 * The scroller's content offsets for a split's new panes, given its axes
 * once the split shows; it can set the leading panes' scrolls too.
 */
export type SplitPlacement = (
  rows: PaneAxis,
  columns: PaneAxis,
) => { readonly top: number; readonly left: number };

/** What the split needs from the grid. */
export interface SplitBarsHost {
  readonly viewport: HTMLElement;
  readonly scroller: HTMLElement;
  readonly geometry: GeometryLayoutController;
  theme(): Theme;
  /** Show a split on the active sheet, or remove it with null, placed by `place`. */
  setSplit(split: SheetSplit | null, place: SplitPlacement): void;
  scheduleRender(): void;
}

/** A wheel's line, as browsers count `DOM_DELTA_LINE`, in CSS pixels. */
const WHEEL_LINE_PX = 16;

/**
 * The split's commands and bars over the active sheet's panes. A drag moves
 * a bar, or both where they cross; a drag to the window's edge or a
 * double-click removes it, as in Excel. Touch leaves the bars where they
 * are: Excel's phone and tablet apps have no Split command, so a split there
 * only shows.
 */
export class SplitBars {
  private readonly row_bar: HTMLDivElement;
  private readonly column_bar: HTMLDivElement;
  private readonly abort = new AbortController();

  constructor(private readonly host: SplitBarsHost) {
    this.row_bar = this.create_bar("rows");
    this.column_bar = this.create_bar("columns");
    const signal = this.abort.signal;
    // Not passive: a wheel over a split's top or left pane scrolls that pane, not the scroller.
    host.scroller.addEventListener("wheel", this.on_wheel, { passive: false, signal });
    // Before the press selects: the pane it lands in becomes the active one, as in Excel.
    host.scroller.addEventListener("pointerdown", this.activate_pane, { capture: true, signal });
  }

  /**
   * Excel's View › Split: remove the split, or split the window above and
   * left of the active cell `cell`, where the window shows it. A cell in the
   * window's first row or column, or past its last, splits only the other
   * axis; the window's top-left cell, or one outside the window both ways,
   * splits it into four equal panes.
   */
  toggle(cell: { readonly row: number; readonly col: number } | null): void {
    const { geometry, scroller } = this.host;
    if (geometry.split()) {
      this.set(null);
      return;
    }
    // A freeze that stayed, as in a read-only grid, keeps the window whole.
    if (!cell || geometry.frozenRowCount() > 0 || geometry.frozenColumnCount() > 0) return;

    const theme = this.host.theme();
    const width = scroller.clientWidth;
    const height = scroller.clientHeight;
    const y = geometry.screenRowTop(cell.row, geometry.toContent(scroller.scrollTop));
    const x = geometry.screenColumnLeft(cell.col, geometry.scrollLeftOf(scroller));
    const splits_rows = y > theme.headerHeight && y < height - SPLIT_BAR_SIZE;
    const splits_columns = x > theme.rowHeaderWidth && x < width - SPLIT_BAR_SIZE;
    this.set(
      splits_rows || splits_columns
        ? { x: splits_columns ? x : 0, y: splits_rows ? y : 0 }
        : {
            x: Math.round((theme.rowHeaderWidth + width - SPLIT_BAR_SIZE) / 2),
            y: Math.round((theme.headerHeight + height - SPLIT_BAR_SIZE) / 2),
          },
    );
  }

  /**
   * Where Freeze Panes freezes over a split: at the split, as Excel freezes
   * split panes, on the rows and columns that fit above and left of its bars
   * from the sheet's start.
   */
  freezeCell(): { row: number; col: number } {
    const { geometry } = this.host;
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    return {
      row: rows.lead > 0 ? geometry.rowAtOffset(geometry.rowStartFrom(rows.lead)) : 0,
      col:
        columns.lead > 0
          ? geometry.columnAtX(geometry.columnStartFrom(columns.lead))
          : geometry.firstColumn(),
    };
  }

  /** Place the bars where the active sheet's split is, or hide them without one. */
  sync(): void {
    const { geometry, scroller, viewport } = this.host;
    const theme = this.host.theme();
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    // A right-to-left sheet mirrors the layout about the viewport.
    const width = viewport.clientWidth;
    place_bar(this.row_bar, rows.split, {
      left: geometry.mirrorX(0, scroller.clientWidth, width),
      top: theme.headerHeight + rows.lead,
      width: scroller.clientWidth,
      height: SPLIT_BAR_SIZE,
    });
    place_bar(this.column_bar, columns.split, {
      left: geometry.mirrorX(theme.rowHeaderWidth + columns.lead, SPLIT_BAR_SIZE, width),
      top: 0,
      width: SPLIT_BAR_SIZE,
      height: scroller.clientHeight,
    });
  }

  destroy(): void {
    this.abort.abort();
    this.row_bar.remove();
    this.column_bar.remove();
  }

  /**
   * Show `split`, or none. A bar that moves leaves the cells after it where
   * they are on screen. A new bar opens over the cells it divides, so they
   * continue past it, and its top or left pane starts at what the window
   * showed; a bar that goes gives its cells back the same way.
   */
  private set(split: SheetSplit | null): void {
    const { geometry, scroller } = this.host;
    const before_rows = { ...geometry.rowPanes() };
    const before_columns = { ...geometry.columnPanes() };
    const row_scroll = trailingScroll(before_rows, geometry.toContent(scroller.scrollTop));
    const column_scroll = trailingScroll(before_columns, geometry.scrollLeftOf(scroller));
    this.host.setSplit(split, (rows, columns) => {
      const view = geometry.splitView;
      if (rows.split && before_rows.lead === 0) view.top = row_scroll;
      if (columns.split && before_columns.lead === 0) view.left = column_scroll;
      return {
        top: kept_scroll(before_rows, rows, row_scroll),
        left: kept_scroll(before_columns, columns, column_scroll),
      };
    });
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
      if (axis === "columns" || both) {
        next.x = this.host.geometry.viewportX(moved.clientX, box) - SPLIT_BAR_SIZE / 2;
      }
      this.set(this.kept(next));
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
    const x = axis === "columns" || both ? 0 : split.x;
    const y = axis === "rows" || both ? 0 : split.y;
    this.set(x === 0 && y === 0 ? null : { x, y });
  }

  private readonly activate_pane = (event: PointerEvent): void => {
    const { geometry, viewport } = this.host;
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    if (!rows.split && !columns.split) return;

    const theme = this.host.theme();
    const box = viewport.getBoundingClientRect();
    const y = event.clientY - box.top - theme.headerHeight;
    const x = geometry.viewportX(event.clientX, box) - theme.rowHeaderWidth;
    const view = geometry.splitView;
    // A press on the headers keeps that axis's active pane.
    if (rows.split && y >= 0) view.leadRowActive = y < rows.lead;
    if (columns.split && x >= 0) view.leadColumnActive = x < columns.lead;
    geometry.paneVersion += 1;
  };

  private readonly on_wheel = (event: WheelEvent): void => {
    const { geometry, scroller, viewport } = this.host;
    const rows = geometry.rowPanes();
    const columns = geometry.columnPanes();
    if (!rows.split && !columns.split) return;

    const theme = this.host.theme();
    const box = viewport.getBoundingClientRect();
    const y = event.clientY - box.top - theme.headerHeight;
    const x = geometry.viewportX(event.clientX, box) - theme.rowHeaderWidth;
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
    const view = geometry.splitView;
    if (over_top) {
      const bottom = geometry.rowOffset(geometry.rowCount) - rows.lead;
      view.top = Math.max(0, Math.min(bottom, view.top + dy));
    } else if (dy !== 0) scroller.scrollTop += dy;
    if (over_left) {
      const right = geometry.columnLeft(geometry.lastColumn() + 1) - columns.lead;
      view.left = Math.max(0, Math.min(right, view.left + geometry.layoutDx(dx)));
    } else if (dx !== 0) scroller.scrollLeft += dx;
    geometry.paneVersion += 1;
    this.host.scheduleRender();
  };
}

/**
 * The scroller's content offset that keeps an axis's trailing cells in view
 * when its split goes from `before` to `after` (see `SplitBars.set`), from
 * the trailing pane's paint scroll before.
 */
function kept_scroll(before: PaneAxis, after: PaneAxis, paint_scroll: number): number {
  const opened = before.lead === 0 && after.split;
  const closed = before.split && after.lead === 0;
  const bar_shift = opened ? -SPLIT_BAR_SIZE : closed ? SPLIT_BAR_SIZE : 0;
  return Math.max(0, paint_scroll + bar_shift + after.start - after.shift);
}

/** Show `bar` at `box`, in viewport pixels, while its axis is split, else hide it. */
function place_bar(
  bar: HTMLDivElement,
  shown: boolean,
  box: { left: number; top: number; width: number; height: number },
): void {
  bar.hidden = !shown;
  if (!shown) return;
  bar.style.left = `${box.left}px`;
  bar.style.top = `${box.top}px`;
  bar.style.width = `${Math.max(0, box.width)}px`;
  bar.style.height = `${box.height}px`;
}

/** `position` when the bar there lies between `start` and `end`, else 0 (no bar). */
function within(position: number, start: number, end: number): number {
  return position > start && position < end ? Math.round(position) : 0;
}
