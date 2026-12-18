import type { ChartAnchor, Grid } from "@sheetwrite/core";

/*
 * How a showcase's sheet is framed when it opens: zoomed out just far enough
 * that its content shows whole, so the first screen is the workbook, not a
 * corner of it. Columns, charts and slicers always fit the width where a
 * readable zoom allows it; the rows fit too when the sheet is short enough,
 * and a long table runs on under the frame as a long table does.
 *
 * The zoom is the product's own (View › Zoom): a reader can change it back,
 * and the first press, key or scroll in the grid ends the framing for good.
 */

/** The zooms tried, largest first: Excel's own steps between 100% and 50%. */
const ZOOM_STEPS = [1, 0.9, 0.8, 0.75, 0.7, 0.65, 0.6, 0.55, 0.5] as const;

/** A showcase page never opens smaller than this: below it the cells' text is too small to work in. */
const PAGE_ZOOM_FLOOR = 0.6;

/**
 * Under a finger the page stays larger: a chart's and a slicer's buttons keep
 * their touch size at any zoom, so a smaller sheet leaves them no room.
 */
const TOUCH_PAGE_ZOOM_FLOOR = 0.8;

/** The hub's preview is a view of the whole sheet, so it may zoom further out. */
const EMBED_ZOOM_FLOOR = 0.5;

/** Rows and columns searched for content; a sheet with more is a long table. */
const SCAN_ROWS = 120;
const SCAN_COLUMNS = 40;

/** Room the grid's scrollbars take at its right and bottom edges (the widest classic scrollbar plus a pixel). */
const SCROLLBAR_RESERVE = 18;

/**
 * A point this far inside the canvas's top-left corner is over a cell at
 * every zoom step: past the row numbers (wider on a sheet of a million rows)
 * and under the column letters.
 */
const INSIDE_CELLS_X = 120;
const INSIDE_CELLS_Y = 45;

/** Objects are placed by the scenario after the grid mounts; these later passes frame them too. */
const LATE_PASSES_MS = [400, 1200] as const;

/**
 * What an embedded showcase tells the page that frames it once its sheet is
 * framed for good: the showcase hub shows the frame from then, not a sheet
 * that is still zooming.
 */
export const SHEET_FRAMED_MESSAGE = "sheetwrite-showcase-framed";

type Axis = "row" | "col";

/** The canvas's room for content along one axis, in client pixels. */
interface AxisRoom {
  readonly axis: Axis;
  /** The canvas's edge the headers stand on. */
  readonly origin: number;
  /** The last pixel content may reach before the scrollbar. */
  readonly limit: number;
  /** A point on the other axis that is over cells. */
  readonly across: number;
}

/** The last row and column of the active sheet that show a value, within the scanned corner. */
function last_content_cell(grid: Grid): { row: number; col: number } {
  const sheet = grid.getActiveSheet();
  let last_row = -1;
  let last_col = -1;
  for (let row = 0; row < SCAN_ROWS; row++) {
    for (let col = 0; col < SCAN_COLUMNS; col++) {
      if (grid.getCellText({ sheet, row, col }) === "") continue;
      last_row = Math.max(last_row, row);
      last_col = Math.max(last_col, col);
    }
  }

  return { row: last_row, col: last_col };
}

/**
 * The lowest whole number from `low` to `high` that `holds` for, when it holds
 * from there on up to `high`. Both ends are whole numbers: the halving never
 * closes a fractional gap.
 */
function first_where(low: number, high: number, holds: (value: number) => boolean): number {
  let below = low - 1;
  let found = high;
  while (found - below > 1) {
    const middle = Math.floor((below + found) / 2);
    if (holds(middle)) found = middle;
    else below = middle;
  }

  return found;
}

/**
 * The pixel where row or column `index` starts at the grid's current zoom,
 * found by asking the grid which cell is under a point; null when it starts
 * past the room. The grid has no public geometry, and hit-testing answers at
 * once after a zoom, where the drawn objects move a frame later.
 */
function start_of(grid: Grid, room: AxisRoom, index: number): number | null {
  const cell_at = (position: number) =>
    room.axis === "col"
      ? grid.getCellAtPoint(position, room.across)
      : grid.getCellAtPoint(room.across, position);
  // A canvas stands on a fraction of a pixel under a browser zoom or a centred column.
  const origin = Math.ceil(room.origin);
  const inside = origin + (room.axis === "col" ? INSIDE_CELLS_X : INSIDE_CELLS_Y);
  // No cell under a point past the headers is the sheet's own end, so `index` starts there at the latest.
  const reached = (position: number) => {
    const cell = cell_at(position);
    return cell === null || cell[room.axis] >= index;
  };
  if (!reached(room.limit)) return null;
  const first_cell = first_where(origin, inside, (position) => cell_at(position) !== null);

  return first_where(first_cell, Math.floor(room.limit), reached);
}

/** Whether the content and the objects end inside the room along one axis, at the grid's current zoom. */
function fits_along(
  grid: Grid,
  room: AxisRoom,
  last_index: number,
  objects: readonly ChartAnchor[],
): boolean {
  if (start_of(grid, room, last_index + 1) === null) return false;
  const zoom = grid.getZoom();

  return objects.every((anchor) => {
    const start = start_of(grid, room, room.axis === "col" ? anchor.col : anchor.row);
    const extent =
      room.axis === "col" ? anchor.offsetX + anchor.width : anchor.offsetY + anchor.height;
    return start !== null && start + extent * zoom <= room.limit;
  });
}

/**
 * Zooms the active sheet to the largest step at which its content shows
 * whole in `host`: every column and floating object across, and every row
 * down when a step at or above the floor allows it.
 */
function frame_sheet(grid: Grid, host: HTMLElement): void {
  const canvas = host.querySelector<HTMLElement>("canvas.sheetwrite-canvas");
  if (canvas === null || canvas.clientWidth === 0) return;

  const box = canvas.getBoundingClientRect();
  const across: AxisRoom = {
    axis: "col",
    origin: box.left,
    limit: box.right - SCROLLBAR_RESERVE,
    across: box.top + INSIDE_CELLS_Y,
  };
  const down: AxisRoom = {
    axis: "row",
    origin: box.top,
    limit: box.bottom - SCROLLBAR_RESERVE,
    across: box.left + INSIDE_CELLS_X,
  };
  const sheet = grid.getActiveSheet();
  const last = last_content_cell(grid);
  const objects = [...grid.getCharts(sheet), ...grid.getSlicers(sheet)].map(
    (object) => object.anchor,
  );

  const is_embedded = document.documentElement.dataset.embed !== undefined;
  const page_floor = matchMedia("(pointer: coarse)").matches
    ? TOUCH_PAGE_ZOOM_FLOOR
    : PAGE_ZOOM_FLOOR;
  const floor = is_embedded ? EMBED_ZOOM_FLOOR : page_floor;
  let widest_fit: number | undefined;
  for (const zoom of ZOOM_STEPS) {
    if (zoom < floor) break;
    grid.setZoom(zoom);
    if (!fits_along(grid, across, last.col, objects)) continue;
    if (fits_along(grid, down, last.row, objects)) return;
    widest_fit ??= zoom;
  }

  // Too long to show whole: every column, and the rows run on. Too wide as well: 100%, and it scrolls.
  grid.setZoom(widest_fit ?? 1);
}

/**
 * Frames `grid`'s sheet in `host` as it opens and whenever the host changes
 * size, until the reader first works in it. Returns the function that stops.
 */
export function frameOnStart(grid: Grid, host: HTMLElement): () => void {
  const stop = new AbortController();
  const timers: number[] = [];
  const frame = () => {
    if (!stop.signal.aborted && host.isConnected) frame_sheet(grid, host);
  };

  for (const type of ["pointerdown", "keydown", "wheel"] as const) {
    host.addEventListener(type, () => stop.abort(), {
      capture: true,
      passive: true,
      signal: stop.signal,
    });
  }

  let pending = 0;
  const observer = new ResizeObserver(() => {
    cancelAnimationFrame(pending);
    pending = requestAnimationFrame(frame);
  });
  observer.observe(host);
  for (const delay of LATE_PASSES_MS) timers.push(window.setTimeout(frame, delay));
  timers.push(
    window.setTimeout(
      () => {
        if (window.parent !== window)
          window.parent.postMessage(SHEET_FRAMED_MESSAGE, location.origin);
      },
      Math.max(...LATE_PASSES_MS),
    ),
  );
  stop.signal.addEventListener("abort", () => {
    observer.disconnect();
    cancelAnimationFrame(pending);
    for (const timer of timers) window.clearTimeout(timer);
  });

  return () => stop.abort();
}
