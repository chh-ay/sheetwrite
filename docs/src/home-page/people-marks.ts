/**
 * What the scene of the two people shows beside the grids: the covers over
 * numbers that have not landed yet, the server's lines, and the changes that
 * wait for Ana's connection.
 */
import type { CellScalar, Grid } from "@sheetwrite/core";

import { cellAt, pageColumns, part, sized } from "./page-sheet.js";
import type { Box, Flights } from "./people-flights.js";
import {
  type CellEdit,
  HERS_COLUMN,
  LINES,
  MINE_COLUMN,
  type PersonKey,
  SHEET,
} from "./people-plan.js";

const ROW_PX = 32;
/** The server shows as many of its lines as the sheets have rows. */
const LOG_ROWS = 8;
/** Page columns from which four of them, not three, stand between the sheets. */
const ROOMY_COLUMNS = 12;

/* ── Places in the scene ────────────────────────────────────────────── */

export class ScenePlaces {
  private readonly way: HTMLElement;
  private readonly server_head: HTMLElement;

  constructor(
    private readonly section: HTMLElement,
    readonly hosts: Readonly<Record<PersonKey, HTMLElement>>,
  ) {
    this.way = part(section, ".way");
    this.server_head = part(section, ".who.server");
  }

  /** The columns between the sheets do not show on a phone. */
  isWayShown(): boolean {
    return this.way.checkVisibility();
  }

  inSheet(key: PersonKey, row: number, col: number): Box {
    return this.box_of(this.hosts[key], row, col);
  }

  /** The number in the server's line `at`: in the third column between the sheets, or in the second. */
  inLog(at: number): Box {
    return this.isWayShown()
      ? this.box_of(this.way, at, this.is_roomy() ? 2 : 1)
      : this.box_of(this.server_head, 0.5, 3);
  }

  /** Where a change waits for the connection: at the edge of Ana's sheet, in the row of its cell. */
  inQueue(row: number): Box {
    return this.box_of(this.way, row, this.is_roomy() ? 3 : 2);
  }

  private is_roomy(): boolean {
    return pageColumns(this.section.clientWidth).whole >= ROOMY_COLUMNS;
  }

  /** A cell of `element`, counted from its corner, as a box in the scene. */
  private box_of(element: HTMLElement, row: number, col: number): Box {
    const box = element.getBoundingClientRect();
    const scene = this.section.getBoundingClientRect();
    const { column } = pageColumns(this.section.clientWidth);
    const height = sized(ROW_PX);
    return {
      x: box.left - scene.left + col * column,
      y: box.top - scene.top + row * height,
      width: column,
      height,
    };
  }
}

/* ── The covers ─────────────────────────────────────────────────────── */

/** What one sheet shows: both people's numbers by line, as far as the changes have landed. */
export class SheetCover {
  private landed: [mine: CellScalar, hers: CellScalar][] | null = null;
  private covers: readonly HTMLElement[] = [];

  constructor(
    private readonly key: PersonKey,
    private readonly places: ScenePlaces,
    private readonly container: HTMLElement,
    private readonly top: number,
  ) {}

  /** A number that shows from now on. Other cells than the two people's are never covered. */
  land(row: number, col: number, content: CellScalar): void {
    const line = this.landed?.[row - 1];
    if (line === undefined) return;
    if (col === MINE_COLUMN) line[0] = content;
    if (col === HERS_COLUMN) line[1] = content;
  }

  /** Nothing is on its way: the sheet shows what it holds. */
  uncover(grid: Grid): void {
    this.landed = LINES.map((_, line) => [
      this.held_in(grid, line + 1, MINE_COLUMN),
      this.held_in(grid, line + 1, HERS_COLUMN),
    ]);
    this.draw(grid);
  }

  /** Covers each cell that holds something else than it may show yet. */
  draw(grid: Grid): void {
    if (this.landed === null) return;
    const lines = this.landed.map(([mine, hers]): CellScalar[] => [
      mine,
      hers,
      Number(mine) + Number(hers),
    ]);
    const totals = [0, 1, 2].map((col) => lines.reduce((sum, line) => sum + Number(line[col]), 0));
    const next = [...lines, totals].flatMap((line, index) =>
      line.flatMap((shown, col) => {
        const held = this.held_in(grid, index + 1, col + 1);
        if (shown === held || Number.isNaN(shown)) return [];
        const cover = this.cover_at(index + 1, col + 1, String(shown ?? ""));
        if (index === LINES.length) cover.className = "sum";
        return [cover];
      }),
    );
    for (const old of this.covers) old.remove();
    this.container.append(...next);
    this.covers = next;
  }

  private held_in(grid: Grid, row: number, col: number): CellScalar {
    return grid.store.getCell(cellAt(SHEET, this.top + row, col)).resolved;
  }

  private cover_at(row: number, col: number, text: string): HTMLElement {
    const { x, y, width, height } = this.places.inSheet(this.key, row, col);
    const cover = document.createElement("b");
    cover.textContent = text;
    cover.dataset.of = this.key;
    // The grid's lines stay in sight.
    cover.style.cssText = `left:${x}px;top:${y}px;width:${width - 1}px;height:${height - 1}px`;
    return cover;
  }
}

/* ── The server's lines ─────────────────────────────────────────────── */

export interface LogEntry extends CellEdit {
  readonly key: PersonKey;
  readonly line: HTMLElement;
  /** Ana had no connection when it came. */
  isUnseen: boolean;
}

function log_line(version: number, key: PersonKey, { row, content }: CellEdit): HTMLElement {
  const line = document.createElement("p");
  line.className = key;
  const texts = [
    ["small", String(version)],
    ["span", LINES[row - 1]?.[0] ?? ""],
    ["b", String(content ?? "")],
  ] as const;
  for (const [tag, text] of texts) {
    const each = document.createElement(tag);
    each.textContent = text;
    line.append(each);
  }
  return line;
}

/** The server keeps each change as a line, the newest on top. */
export class ServerLog {
  private readonly entries: LogEntry[] = [];

  constructor(private readonly way: HTMLElement) {}

  keep(version: number, key: PersonKey, edit: CellEdit, isUnseen: boolean): LogEntry {
    const kept: LogEntry = { ...edit, key, isUnseen, line: log_line(version, key, edit) };
    kept.line.classList.toggle("unseen", isUnseen);
    this.entries.unshift(kept);
    this.way.prepend(kept.line);
    for (const old of this.entries.splice(LOG_ROWS)) old.line.remove();
    this.entries.forEach(({ line }, at) => line.style.setProperty("--at", String(at)));
    return kept;
  }

  see(seen: LogEntry): void {
    seen.isUnseen = false;
    seen.line.classList.remove("unseen");
  }

  /** The line of `kept`; the last one when it has left already. */
  lineOf(kept: LogEntry): number {
    const at = this.entries.indexOf(kept);
    return at < 0 ? LOG_ROWS - 1 : at;
  }
}

/* ── Ana's changes without a connection ─────────────────────────────── */

/** What waits for the connection, by the row of its cell. */
export class WaitingEdits {
  private readonly parked = new Map<number, HTMLElement>();

  constructor(
    private readonly way: HTMLElement,
    private readonly places: ScenePlaces,
    private readonly flights: Flights,
  ) {}

  async park({ row, col, content }: CellEdit, color: string): Promise<void> {
    const text = String(content ?? "");
    const waiting = this.parked.get(row);
    if (waiting !== undefined) {
      waiting.textContent = text;
      return;
    }
    const each = document.createElement("b");
    each.textContent = text;
    each.style.setProperty("--at", String(row));
    this.parked.set(row, each);
    if (this.places.isWayShown()) {
      const from = this.places.inSheet("hers", row, col);
      await this.flights.fly({ from, to: this.places.inQueue(row), color, text });
    }
    // It may have left for the server during its flight.
    if (this.parked.get(row) === each) this.way.append(each);
  }

  /** Takes the row's change out of the queue, and tells where it leaves from. */
  leave({ row, col }: CellEdit): Box {
    const waiting = this.parked.get(row);
    const from = waiting?.isConnected
      ? this.places.inQueue(row)
      : this.places.inSheet("hers", row, col);
    waiting?.remove();
    this.parked.delete(row);
    return from;
  }
}
