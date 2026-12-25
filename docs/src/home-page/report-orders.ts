/**
 * The made-up orders of the report, and the canvas that shows each of them as
 * a square beside the row of the pivot table that counts it.
 */
import { clamp, easeOut, frames, isStill, pageUnit, sharp } from "./page-sheet.js";

export const ORDER_COUNT = 2_400;
/** The number of columns that the pivot table takes; the squares start after them. */
export const TABLE_COLUMNS = 2;
export const FIELDS = ["Region", "Product", "Channel", "Quarter"] as const;
export type Field = (typeof FIELDS)[number];

const PRICES = { Bag: 48, Folder: 9, Lamp: 64, Pad: 12, Pen: 4 } as const;
type Product = keyof typeof PRICES;
/** How often each item is ordered, in the order in which the table lists them. */
const PRODUCT_WEIGHTS: readonly (readonly [Product, number])[] = [
  ["Bag", 4],
  ["Folder", 7],
  ["Lamp", 3],
  ["Pad", 12],
  ["Pen", 9],
];
const REGION_WEIGHTS = [
  ["East", 5],
  ["North", 9],
  ["South", 6],
  ["West", 12],
] as const;
const CHANNEL_WEIGHTS = [
  ["Phone", 3],
  ["Shop", 8],
  ["Web", 12],
] as const;
const QUARTER_WEIGHTS = [
  ["Q1", 6],
  ["Q2", 7],
  ["Q3", 5],
  ["Q4", 11],
] as const;
export const FIELD_ITEMS: Readonly<Record<Field, readonly string[]>> = {
  Region: REGION_WEIGHTS.map(([name]) => name),
  Product: PRODUCT_WEIGHTS.map(([name]) => name),
  Channel: CHANNEL_WEIGHTS.map(([name]) => name),
  Quarter: QUARTER_WEIGHTS.map(([name]) => name),
};

const MOST_PIECES = 9;
const FIRST_SEED = 7;
/** Lehmer's generator of random numbers, with the numbers of Park and Miller. */
const SEED_FACTOR = 16_807;
const SEED_LIMIT = 2_147_483_647;

export type Order = Readonly<Record<Field, string>> & { readonly Revenue: number };

/** The same orders on every visit. */
export function madeUpOrders(): Order[] {
  let seed = FIRST_SEED;
  const random = (): number => {
    seed = (seed * SEED_FACTOR) % SEED_LIMIT;
    return seed / SEED_LIMIT;
  };
  const pick = <Item extends string>(weights: readonly (readonly [Item, number])[]): Item => {
    let rest = random() * weights.reduce((total, [, weight]) => total + weight, 0);
    for (const [name, weight] of weights) {
      rest -= weight;
      if (rest < 0) return name;
    }
    throw new Error("The weights of the made-up orders are empty");
  };
  return Array.from({ length: ORDER_COUNT }, () => {
    const region = pick(REGION_WEIGHTS);
    const product = pick(PRODUCT_WEIGHTS);
    const channel = pick(CHANNEL_WEIGHTS);
    const quarter = pick(QUARTER_WEIGHTS);
    return {
      Region: region,
      Product: product,
      Channel: channel,
      Quarter: quarter,
      Revenue: PRICES[product] * (1 + Math.floor(random() * MOST_PIECES)),
    };
  });
}

/** One row of the pivot table, counted from the table's first, and the item it shows. */
export interface TableLine {
  readonly at: number;
  readonly outer?: string;
  readonly inner?: string;
}

/** Where the squares stand in the section, in CSS pixels. */
export interface SquaresLayout {
  readonly column: number;
  readonly gutter: number;
  readonly row: number;
  /** The table's first row, counted in rows of the section. */
  readonly tableRow: number;
  /** The side of a square; beside a closed group it is half of it. */
  readonly square: number;
  /** How many of the orders this window shows. */
  readonly orders: number;
}

export interface TableOnShow {
  readonly rows: Field;
  readonly columns: Field;
  readonly shown: readonly TableLine[];
  /** The same table with every group open. */
  readonly all: readonly TableLine[];
}

/** The orders beside one row of the table: they fill a cell's height, then go on to the right. */
interface SquaresOfRow {
  readonly list: readonly number[];
  readonly side: number;
  readonly tall: number;
}

export interface OrderSquares {
  /** Sends each square to the row that counts it; the result says whether any group is closed. */
  place(layout: SquaresLayout, table: TableOnShow): boolean;
  /** Ends the flight at once. */
  land(): void;
  redraw(): void;
  /** The order whose square is under this point of the window, or -1. */
  orderAt(clientX: number, clientY: number): number;
  /** Outlines the square of this order; -1 outlines none. */
  point(order: number): void;
}

const COLORS = ["#e84830", "#1673ba", "#f0a21c", "#0f8a62", "#7a48b0"];
const FLIGHT_MS = 900;
/** The squares start one after another, within this time. */
const STARTS_MS = 380;
/** The frames go on this much longer, so that the last one shows every square in its place. */
const LAST_FRAME_MS = 50;
const SMALLEST_SIDE_PX = 0.5;
const OUTLINE_PX = 3;
/** Each square has three numbers: x, y and side. */
const PARTS = 3;

/** Orders by their items of the two fields that group the table. */
function orders_by_items(orders: readonly Order[], outer: Field, inner: Field) {
  const groups = new Map<string, number[]>();
  orders.forEach((order, index) => {
    const key = `${order[outer]} ${order[inner]}`;
    const group = groups.get(key);
    if (group) group.push(index);
    else groups.set(key, [index]);
  });
  return groups;
}

/** What each group holds, in the order of its rows. */
function items_within(lines: readonly TableLine[]): Map<string, string[]> {
  const within = new Map<string, string[]>();
  let items: string[] = [];
  for (const { outer, inner } of lines) {
    if (outer !== undefined) within.set(outer, (items = []));
    else if (inner !== undefined) items.push(inner);
  }
  return within;
}

export function createOrderSquares(
  section: HTMLElement,
  canvas: HTMLCanvasElement,
  orders: readonly Order[],
): OrderSquares {
  const now = new Float32Array(ORDER_COUNT * PARTS);
  const from = new Float32Array(ORDER_COUNT * PARTS);
  const to = new Float32Array(ORDER_COUNT * PARTS);
  const starts = Float32Array.from({ length: ORDER_COUNT }, () => Math.random() * STARTS_MS);
  const colors = new Uint8Array(ORDER_COUNT);
  const old_colors = new Uint8Array(ORDER_COUNT);
  /** By the row's place in the section. */
  const members = new Map<number, SquaresOfRow>();
  let layout: SquaresLayout | undefined;
  let moved_at = -Infinity;
  let pointed = -1;

  /** Moves one number of a square on its way, and gives it back. */
  const moved = (index: number, part: number): number => {
    const start = from[index] ?? 0;
    return (now[index] = start + ((to[index] ?? 0) - start) * part);
  };

  function draw_outline(context: CanvasRenderingContext2D, scale: number): void {
    const [x = 0, y = 0, side = 0] = now.subarray(pointed * PARTS, (pointed + 1) * PARTS);
    context.strokeStyle = getComputedStyle(section).getPropertyValue("--ink");
    context.lineWidth = OUTLINE_PX * scale;
    context.strokeRect(
      (x - 2) * scale,
      (y - 2) * scale,
      (side + OUTLINE_PX) * scale,
      (side + OUTLINE_PX) * scale,
    );
  }

  const ask = frames(section, (time) => {
    const { context } = sharp(canvas);
    const scale = devicePixelRatio;
    // The same rounding for every edge, so that the gaps lie on the lines of the sheet at any zoom.
    context.setTransform(1, 0, 0, 1, 0, 0);
    const gap = Math.max(1, Math.round(scale * pageUnit()));
    const since = isStill() ? Infinity : time - moved_at;
    const count = layout?.orders ?? 0;
    for (let order = 0; order < count; order++) {
      const flown = (since - (starts[order] ?? 0)) / (FLIGHT_MS - STARTS_MS);
      const part = easeOut(clamp(flown, 0, 1));
      const x = moved(order * PARTS, part);
      const y = moved(order * PARTS + 1, part);
      const side = moved(order * PARTS + 2, part);
      if (side < SMALLEST_SIDE_PX) continue;
      const color = (part < 0.5 ? old_colors : colors)[order] ?? 0;
      context.fillStyle = COLORS[color] ?? "";
      const left = Math.round(x * scale);
      const top = Math.round(y * scale);
      context.fillRect(
        left,
        top,
        Math.round((x + side) * scale) - left - gap,
        Math.round((y + side) * scale) - top - gap,
      );
    }
    if (pointed >= 0) draw_outline(context, scale);
    return since < FLIGHT_MS + LAST_FRAME_MS;
  });

  /** Each order goes into the cells beside the number that counts it; one that no row counts disappears. */
  function place(next: SquaresLayout, { rows, columns, shown, all }: TableOnShow): boolean {
    layout = next;
    const inner_items = FIELD_ITEMS[columns];
    const groups = orders_by_items(orders.slice(0, next.orders), rows, columns);
    const within = items_within(all);
    from.set(now);
    to.set(now);
    for (let order = 0; order < ORDER_COUNT; order++) to[order * PARTS + 2] = 0;
    old_colors.set(colors);
    members.clear();

    const put = (at: number, group: string, side: number, kinds: readonly string[]): void => {
      const tall = Math.round(next.row / side);
      const list: number[] = [];
      for (const kind of kinds) {
        for (const order of groups.get(`${group} ${kind}`) ?? []) {
          to[order * PARTS] =
            next.gutter + TABLE_COLUMNS * next.column + Math.floor(list.length / tall) * side;
          to[order * PARTS + 1] = (next.tableRow + at) * next.row + (list.length % tall) * side;
          to[order * PARTS + 2] = side;
          colors[order] = inner_items.indexOf(kind);
          list.push(order);
        }
      }
      members.set(next.tableRow + at, { list, side, tall });
    };

    let group = "";
    let is_any_closed = false;
    shown.forEach(({ at, outer, inner }, index) => {
      if (outer !== undefined) group = outer;
      if (inner !== undefined) put(at, group, next.square, [inner]);
      else if (outer !== undefined && shown[index + 1]?.inner === undefined) {
        is_any_closed = true;
        put(at, group, next.square / 2, within.get(group) ?? []);
      }
    });
    moved_at = performance.now();
    if (isStill()) now.set(to);
    ask();
    return is_any_closed;
  }

  return {
    place,
    land() {
      now.set(to);
      from.set(to);
      ask();
    },
    redraw: ask,
    orderAt(client_x, client_y) {
      if (layout === undefined) return -1;
      const box = section.getBoundingClientRect();
      const x = client_x - box.left - layout.gutter - TABLE_COLUMNS * layout.column;
      const y = client_y - box.top;
      const beside = members.get(Math.floor(y / layout.row));
      if (x < 0 || beside === undefined) return -1;
      const { list, side, tall } = beside;
      return list[Math.floor(x / side) * tall + Math.floor((y % layout.row) / side)] ?? -1;
    },
    point(order) {
      pointed = order;
      ask();
    },
  };
}
