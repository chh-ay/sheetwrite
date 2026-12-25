/**
 * A sheet with a million orders that loads by page, and a wall with one square
 * for each page: the loaded ones are lit, a frame marks the page on the screen.
 */
import { createGrid, type DataSource, initSheetwrite, type Theme } from "@sheetwrite/core";

import {
  cellAt,
  clamp,
  count,
  easeOut,
  followInBar,
  frames,
  isStill,
  onThemeChange,
  pageColumns,
  pageGridTheme,
  pageUnit,
  part,
  QUIET,
  scrollsWhenEntered,
  sharp,
  sized,
  type StartScene,
} from "./page-sheet.js";

const SHEET = "orders";
const ROWS = 1_000_000;
const PAGE_ROWS = 256;
const PAGES = Math.ceil(ROWS / PAGE_ROWS);
/** About what a server on the same continent needs. */
const LATENCY_MS = 160;
const ROW_PX = 32;
const NARROW_PX = 700;

const REGIONS = ["East", "North", "South", "West"] as const;
interface Product {
  readonly name: string;
  readonly price: number;
}
const PRODUCTS: readonly [Product, ...Product[]] = [
  { name: "Bag", price: 48 },
  { name: "Folder", price: 9 },
  { name: "Lamp", price: 64 },
  { name: "Pad", price: 12 },
  { name: "Pen", price: 4 },
];
const MOST_UNITS = 18;

interface OrderField {
  readonly key: "region" | "product" | "units" | "revenue";
  readonly header: string;
  readonly isNumber: boolean;
  readonly numberFormat?: string;
}
const FIELDS: readonly OrderField[] = [
  { key: "region", header: "Region", isNumber: false },
  { key: "product", header: "Product", isNumber: false },
  { key: "units", header: "Units", isNumber: true },
  { key: "revenue", header: "Revenue", isNumber: true, numberFormat: "$#,##0" },
];

const pick = <Item>(list: readonly [Item, ...Item[]], at: number): Item =>
  list[at % list.length] ?? list[0];

/** The same orders on every visit. */
function order_at(row: number) {
  const units = 1 + ((row * 37) % MOST_UNITS);
  const { name, price } = pick(PRODUCTS, row * 7);
  return { region: pick(REGIONS, row * 13), product: name, units, revenue: units * price };
}

function in_bytes(bytes: number): string {
  return bytes < 1_000_000
    ? `${count(Math.round(bytes / 1_000))} KB`
    : `${count(Math.round(bytes / 1_000_000))} MB`;
}

/* ── The orders ─────────────────────────────────────────────────────── */

interface LoadedRows {
  readonly start: number;
  readonly end: number;
  /** All rows and bytes since the start of the scene. */
  readonly rowsSoFar: number;
  readonly bytesSoFar: number;
}

/** Stands in for the server that a real app asks for its rows. */
function order_source(on_load: (loaded: LoadedRows) => void): DataSource {
  const encoder = new TextEncoder();
  let rows_so_far = 0;
  let bytes_so_far = 0;
  return {
    capabilities: { columns: "full-width" },
    async getRows({ start, end, columns, revision, signal }) {
      await new Promise((resolve) => setTimeout(resolve, LATENCY_MS));
      signal.throwIfAborted();
      const rows = Array.from({ length: Math.min(end, ROWS) - start }, (_, index) =>
        order_at(start + index),
      );
      rows_so_far += rows.length;
      bytes_so_far += encoder.encode(JSON.stringify(rows)).byteLength;
      on_load({ start, end, rowsSoFar: rows_so_far, bytesSoFar: bytes_so_far });
      return { start, columns, rows, revision };
    },
  };
}

/* ── The wall ───────────────────────────────────────────────────────── */

const SETTLE_MS = 700;
/** How much larger a page arrives, in squares on every side. */
const ARRIVAL_GROWTH = 1.1;
const REST_ALPHA = 0.4;
const FRAME_PX = 2;
const FRAME_DISTANCE_PX = 1.5;
/** Squares in a row's height, as in the report. */
const SMALL_STEPS = 4;
/** Where the wall has no room for all pages in large squares, as on a phone. */
const TINY_STEPS = 8;
const LARGE_SQUARE_PX = 8;

interface WallLayout {
  readonly step: number;
  /** Squares in a line of the wall. */
  readonly across: number;
}

function wall_layout(wall: HTMLElement): WallLayout {
  const square = sized(LARGE_SQUARE_PX);
  const room = Math.floor(wall.clientWidth / square) * Math.floor(wall.clientHeight / square);
  const step = sized(ROW_PX) / (room >= PAGES ? SMALL_STEPS : TINY_STEPS);
  return { step, across: Math.round(wall.clientWidth / step) };
}

interface PageWall {
  /** Lights the pages that hold the rows from `start` up to `end`. */
  light(start: number, end: number): void;
  /** Puts the frame around the page that holds `row`. */
  mark(row: number): void;
  redraw(): void;
}

function create_wall(section: HTMLElement, wall: HTMLCanvasElement): PageWall {
  /** When each page arrived; -1 for those that did not. */
  const lit_at = new Float64Array(PAGES).fill(-1);
  let marked_page = 0;

  const redraw = frames(section, (time) => {
    const { context } = sharp(wall);
    const style = getComputedStyle(section);
    const { step, across } = wall_layout(wall);
    const scale = devicePixelRatio;
    const gap = Math.max(1, Math.round(scale * pageUnit()));
    const is_still = isStill();
    context.setTransform(1, 0, 0, 1, 0, 0);

    /** A square whose edges round as the sheet's lines do; `more` makes it larger on every side. */
    const square_of = (page: number, more = 0): [number, number, number, number] => {
      const x = (page % across) * step;
      const y = Math.floor(page / across) * step;
      const left = Math.round((x - more) * scale);
      const top = Math.round((y - more) * scale);
      return [
        left,
        top,
        Math.round((x + step + more) * scale) - left - gap,
        Math.round((y + step + more) * scale) - top - gap,
      ];
    };

    context.fillStyle = style.getPropertyValue("--line-strong");
    context.globalAlpha = REST_ALPHA;
    lit_at.forEach((arrival, page) => {
      if (arrival < 0) context.fillRect(...square_of(page));
    });

    let is_moving = false;
    context.globalAlpha = 1;
    context.fillStyle = style.getPropertyValue("--green");
    lit_at.forEach((arrival, page) => {
      if (arrival < 0) return;
      const age = is_still ? 1 : clamp((time - arrival) / SETTLE_MS, 0, 1);
      if (age < 1) is_moving = true;
      // A page arrives large and settles into its place.
      context.fillRect(...square_of(page, (1 - easeOut(age)) * step * ARRIVAL_GROWTH));
    });

    context.strokeStyle = style.getPropertyValue("--ink");
    context.lineWidth = FRAME_PX * scale;
    context.strokeRect(...square_of(marked_page, FRAME_DISTANCE_PX));
    return is_moving;
  });

  return {
    light(start, end) {
      const time = performance.now();
      const last = Math.min(PAGES - 1, Math.floor((end - 1) / PAGE_ROWS));
      for (let page = Math.floor(start / PAGE_ROWS); page <= last; page++) {
        if (lit_at[page] === -1) lit_at[page] = time;
      }
      redraw();
    },
    mark(row) {
      marked_page = Math.floor(row / PAGE_ROWS);
      redraw();
    },
    redraw,
  };
}

/** The page whose square is under the pointer. */
function page_under(wall: HTMLElement, { clientX: x, clientY: y }: PointerEvent): number | null {
  const box = wall.getBoundingClientRect();
  const { step, across } = wall_layout(wall);
  const column = Math.min(across - 1, Math.floor((x - box.left) / step));
  const page = Math.floor((y - box.top) / step) * across + column;
  return page >= 0 && page < PAGES ? page : null;
}

/* ── The scene ──────────────────────────────────────────────────────── */

const REST_MS = 140;
/** A row that is off by less than this part of its height stands well enough. */
const REST_TOLERANCE = 0.01;

export const startMillionRows: StartScene = async (section) => {
  await initSheetwrite();
  const host = part<HTMLElement>(section, "#orders");
  const wall_canvas = part<HTMLCanvasElement>(section, ".wall");
  const loaded = part(section, "[data-loaded]");
  const bytes = part(section, "[data-bytes]");
  const all = part(section, "[data-all]");
  const wall = create_wall(section, wall_canvas);

  // The numbers of the orders take the first column, the fields one each.
  const is_narrow = section.clientWidth < NARROW_PX;
  const fields = FIELDS.filter(({ key }) => !(is_narrow && key === "units"));
  const column_width = (): number => pageColumns(section.clientWidth).column;
  const theme = (): Partial<Theme> => ({ ...pageGridTheme(), rowHeaderWidth: column_width() });

  const grid = createGrid(host, {
    workbook: {
      activeSheet: SHEET,
      sheets: [
        {
          id: SHEET,
          name: "Orders",
          rowCount: ROWS,
          columns: fields.map(({ key, header, isNumber: is_number, numberFormat: format }) => ({
            key,
            header,
            width: column_width(),
            cellStyle: {
              alignment: { vertical: "center", ...(is_number && { horizontal: "right" }) },
            },
            ...(format !== undefined && { numberFormat: format }),
          })),
        },
      ],
    },
    presentation: "data-grid",
    datasource: order_source(({ start, end, rowsSoFar: rows, bytesSoFar: sent }) => {
      loaded.textContent = count(rows);
      bytes.textContent = in_bytes(sent);
      all.textContent = in_bytes((sent / rows) * ROWS);
      wall.light(start, end);
    }),
    datasourceStorage: { mode: "paged", chunkRows: PAGE_ROWS },
    theme: theme(),
    readOnly: true,
    config: QUIET,
  });
  followInBar(grid, host);
  scrollsWhenEntered(host);

  let rest_timer = 0;
  grid.on("scroll", ({ scrollTop: scroll_top }) => {
    const position = scroll_top / sized(ROW_PX);
    const top_row = clamp(Math.floor(position), 0, ROWS - 1);
    wall.mark(top_row);
    // At rest, its rows stand on the page's.
    clearTimeout(rest_timer);
    rest_timer = window.setTimeout(() => {
      const over = scroll_top / sized(ROW_PX) - top_row;
      if (over <= REST_TOLERANCE || over >= 1 - REST_TOLERANCE) return;
      grid.scrollToCell(cellAt(SHEET, over < 0.5 ? top_row : top_row + 1, 0));
    }, REST_MS);
  });
  wall_canvas.addEventListener("pointerdown", (event) => {
    const page = page_under(wall_canvas, event);
    if (page === null) return;
    wall.mark(page * PAGE_ROWS);
    grid.scrollToCell(cellAt(SHEET, page * PAGE_ROWS, 0));
  });

  onThemeChange(() => {
    grid.replaceTheme(theme());
    wall.redraw();
  });
  new ResizeObserver(() => {
    const width = column_width();
    grid.applyRemoteOperations(
      fields.map((_, col) => ({ op: "setColumn", sheet: SHEET, col, patch: { width } })),
    );
    grid.replaceTheme(theme());
    wall.redraw();
  }).observe(host);
};
