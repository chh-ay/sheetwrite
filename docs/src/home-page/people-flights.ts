/**
 * The changed cells that fly between the two people's sheets and the server:
 * when each may leave, and how it is drawn on its way.
 *
 * The changed cell itself travels, filled, with its number where a cell has it.
 * Squares as large as those of the report come off its back: the faster it is,
 * the longer the tail; at rest there is none.
 */
import { clamp, frames, isStill, pageUnit, sharp, sized } from "./page-sheet.js";

/** A cell's place, in CSS pixels from the scene's corner. */
export interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface FlightPlan {
  readonly from: Box;
  readonly to: Box;
  readonly color: string;
  readonly text: string;
  /** Keeps the cell where it lands, until it is released or goes on from there. */
  readonly holds?: boolean;
  /** It takes off from a stop, so it has its color already. */
  readonly goesOn?: boolean;
}

export interface Flight extends FlightPlan {
  readonly begin: number;
  /** When it stopped to hold its place. */
  released?: number;
}

export interface Flights {
  /** Resolves when the cell has landed; to `null` for readers who want no motion. */
  fly(plan: FlightPlan): Promise<Flight | null>;
  /** Lets a cell that holds its place fade away. */
  release(flight: Flight): void;
  /** Takes a cell away at once. */
  remove(flight: Flight): void;
  /** Resolves when the next change may leave: those that start together go one after the other. */
  waitForTurn(): Promise<void>;
  /** The rest of the change number `index` before it leaves, of several that go together. */
  waitInLine(index: number): Promise<void>;
  /** The stop at the server. */
  stopOver(): Promise<void>;
}

const FLIGHT_MS = 820;
/** The cell takes on its color before it leaves, and loses it after it has landed. */
const LIFT = 0.14;
const LAND = 0.86;
const FADE_MS = 200;
const STOP_MS = 260;
const APART_MS = 240;
/** Squares over the height of a cell. */
const DOWN = 4;
/** Squares along the tail. */
const TAIL = 5;
const LAG_STEP = 0.011;
const LAG_SPREAD = 0.8;
/** How far behind each square of the tail is, as parts of the flight. */
const LAGS: readonly number[] = Array.from(
  { length: TAIL * DOWN },
  (_, index) => (Math.floor(index / DOWN) + 1 + Math.random() * LAG_SPREAD) * LAG_STEP,
);
const TEXT_PX = 15;
/** From the number to the cell's right edge, as in the grid. */
const TEXT_PADDING_PX = 6;

function pause_for(time: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, time));
}

/** Slow at both ends. */
const smooth = (part: number): number => part ** 3 * (part * (part * 6 - 15) + 10);

/** Where the flight is after `part` of its time. */
function place_at({ from, to }: FlightPlan, part: number): readonly [x: number, y: number] {
  const own = smooth(clamp((part - LIFT) / (LAND - LIFT), 0, 1));
  return [from.x + (to.x - from.x) * own, from.y + (to.y - from.y) * own];
}

interface Brush {
  readonly context: CanvasRenderingContext2D;
  /** Device pixels in a CSS pixel; the context itself is not scaled. */
  readonly scale: number;
  /** Between two squares, in device pixels. */
  readonly gap: number;
  readonly paper: string;
}

function draw_tail({ context, scale, gap }: Brush, flight: Flight, part: number): void {
  const { from, to } = flight;
  const [x, y] = place_at(flight, part);
  const side = from.height / DOWN;
  // The tail comes out of the side that looks back.
  const back = to.x >= from.x ? 0 : from.width - side;
  LAGS.forEach((lag, index) => {
    const [tail_x, tail_y] = place_at(flight, part - lag);
    if (Math.hypot(tail_x - x, tail_y - y) < side) return;
    const less = 1 - Math.floor(index / DOWN) / TAIL;
    const wide = Math.max(1, Math.round(side * scale * less) - gap);
    context.fillRect(
      Math.round((tail_x + back) * scale),
      Math.round((tail_y + (index % DOWN) * side) * scale),
      wide,
      wide,
    );
  });
}

function draw_cell({ context, scale, gap, paper }: Brush, flight: Flight, part: number): void {
  const { width, height } = flight.from;
  const [x, y] = place_at(flight, part);
  const left = Math.round(x * scale);
  const top = Math.round(y * scale);
  context.fillRect(
    left,
    top,
    Math.round((x + width) * scale) - left - gap,
    Math.round((y + height) * scale) - top - gap,
  );
  // It becomes the cell's own number while the color goes.
  context.fillStyle = paper;
  context.fillText(
    flight.text,
    (x + width - sized(TEXT_PADDING_PX) - 1) * scale,
    (y + height / 2) * scale,
  );
}

/** Draws the flight as it is at `time`; `false` once nothing of it is left. */
function draw_flight(brush: Brush, flight: Flight, time: number): boolean {
  const { context } = brush;
  const part = (time - flight.begin) / FLIGHT_MS;
  // At the server it stops as it is, and goes on from there.
  const landed_at = flight.released ?? (flight.holds ? time : flight.begin + FLIGHT_MS);
  const after = time - landed_at;
  if (after >= FADE_MS) return false;
  const arriving = flight.goesOn ? 1 : clamp(part / LIFT, 0, 1);
  context.globalAlpha = after > 0 ? 1 - after / FADE_MS : arriving;
  context.fillStyle = flight.color;
  draw_tail(brush, flight, part);
  draw_cell(brush, flight, part);
  return true;
}

export function createFlights(section: HTMLElement, canvas: HTMLCanvasElement): Flights {
  const is_still = isStill();
  const flights = new Set<Flight>();
  let next_start = 0;

  const ask = frames(section, (time) => {
    const { context } = sharp(canvas);
    const scale = devicePixelRatio;
    // Edges on whole device pixels keep the squares sharp.
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.font = `700 ${sized(TEXT_PX) * scale}px Archivo, system-ui, sans-serif`;
    context.textAlign = "right";
    context.textBaseline = "middle";
    const brush: Brush = {
      context,
      scale,
      gap: Math.max(1, Math.round(scale * pageUnit())),
      paper: getComputedStyle(section).getPropertyValue("--paper").trim(),
    };
    for (const flight of flights) {
      if (!draw_flight(brush, flight, time)) flights.delete(flight);
    }
    context.globalAlpha = 1;
    return flights.size > 0;
  });

  return {
    async fly(plan) {
      if (is_still) return null;
      const flight: Flight = { ...plan, begin: performance.now() };
      flights.add(flight);
      ask();
      await pause_for(FLIGHT_MS);
      return flight;
    },
    release(flight) {
      flight.released = performance.now();
      ask();
    },
    remove(flight) {
      flights.delete(flight);
    },
    waitForTurn() {
      const now = performance.now();
      const start = Math.max(now, next_start);
      next_start = start + (is_still ? 0 : APART_MS);
      return pause_for(start - now);
    },
    waitInLine(index) {
      return pause_for(is_still ? 0 : index * APART_MS);
    },
    stopOver() {
      return pause_for(is_still ? 0 : STOP_MS);
    },
  };
}
