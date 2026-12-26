/**
 * Two people plan together: two grids, each with its own connection to one
 * server in this page, and what the reader sees of the changes between them.
 *
 * The sheets are in step at once. What one sees is the same change again, slow
 * enough to follow: the changed cell leaves its sheet, stops at the server, and
 * lands in the other sheet. Until it lands, that sheet's cells are covered with
 * the numbers they showed before.
 */
import type { CellAddress, VersionedOperation } from "@sheetwrite/core";

import { PageServer } from "../showcases/shared-sheet.js";
import {
  colorsOf,
  cellAt,
  entry,
  onThemeChange,
  pageColumns,
  pageGridTheme,
  pageRowOf,
  part,
  type StartScene,
} from "./page-sheet.js";
import { createFlights, type Flight, type Flights } from "./people-flights.js";
import { type LogEntry, ScenePlaces, ServerLog, SheetCover, WaitingEdits } from "./people-marks.js";
import {
  editsOf,
  firstDocument,
  HERS_COLUMN,
  LINES,
  MINE_COLUMN,
  type PersonKey,
  SHEET,
} from "./people-plan.js";
import { Person } from "./people-window.js";

const HIGHLIGHT_MS = 700;
/** 35 percent, as the last two digits of a color. */
const HIGHLIGHT_ALPHA = "59";

/* ── The changes between the sheets ─────────────────────────────────── */

interface CourierOptions {
  readonly section: HTMLElement;
  readonly top: number;
  readonly places: ScenePlaces;
  readonly flights: Flights;
  readonly waiting: WaitingEdits;
  readonly log: ServerLog;
  readonly covers: Readonly<Record<PersonKey, SheetCover>>;
  readonly persons: Readonly<Record<PersonKey, Person>>;
  isOnline(): boolean;
  /** A change has landed. */
  onLanded(): void;
}

interface Stopped {
  readonly kept: LogEntry;
  /** The cell that stands at the server; `null` without motion. */
  readonly flight: Flight | null;
}

/** Shows each version of the server as a flight from one sheet to the other. */
class Courier {
  private under_way = 0;
  /** Resolves when the server shows all versions before the next one. */
  private logged: Promise<unknown> = Promise.resolve();
  /** What the server keeps for Ana until she is back. */
  private readonly for_her: LogEntry[] = [];
  private readonly head: HTMLElement;

  /** A sheet was still being loaded when it should have been uncovered. */
  private is_late = false;

  constructor(private readonly options: CourierOptions) {
    this.head = part(options.section, "[data-head]");
  }

  get isIdle(): boolean {
    return this.under_way === 0;
  }

  /** Both sheets show what they hold; one that is loaded again does so once it is open. */
  uncover(): void {
    const { covers, persons } = this.options;
    this.is_late = false;
    for (const key of ["mine", "hers"] as const) {
      const { grid } = persons[key];
      if (grid === undefined) this.is_late = true;
      else covers[key].uncover(grid);
    }
  }

  /** The state of a sheet has changed. */
  look(): void {
    if (this.is_late && this.isIdle) this.uncover();
  }

  async carry(operation: VersionedOperation): Promise<void> {
    this.under_way += 1;
    const key = operation.clientMutationId?.startsWith("hers") ? "hers" : "mine";
    const logging = this.bring(operation, key, this.logged);
    this.logged = logging;
    const stopped = await logging;
    await this.options.flights.stopOver();
    await Promise.all(
      stopped.map(async ({ kept, flight }) => {
        if (!kept.isUnseen) {
          await this.deliver(key === "mine" ? "hers" : "mine", kept, flight);
          return;
        }
        this.for_her.push(kept);
        if (flight !== null) this.options.flights.release(flight);
      }),
    );
    this.land();
  }

  /** Ana is back: she gets what the server kept for her. */
  async catchUp(): Promise<void> {
    this.under_way += 1;
    await Promise.all(
      this.for_her.splice(0).map(async (kept, index) => {
        await this.options.flights.waitInLine(index);
        await this.deliver("hers", kept, null);
      }),
    );
    this.land();
  }

  /** From the changed sheet to the server, which writes the change down. */
  private async bring(
    { version, operations }: VersionedOperation,
    key: PersonKey,
    before: Promise<unknown>,
  ): Promise<Stopped[]> {
    const { flights, places, waiting, log, top } = this.options;
    await flights.waitForTurn();
    const brought = await Promise.all(
      editsOf(operations, top).map(async (edit) => {
        const flight = await flights.fly({
          from: key === "hers" ? waiting.leave(edit) : places.inSheet(key, edit.row, edit.col),
          to: places.inLog(0),
          color: this.color_of(key),
          text: String(edit.content ?? ""),
          holds: true,
        });
        return { edit, flight };
      }),
    );
    // The server's lines stand in the order of its versions.
    await before;
    const is_unseen = key === "mine" && !this.options.isOnline();
    const stopped = brought.map(({ edit, flight }) => ({
      kept: log.keep(version, key, edit, is_unseen),
      flight,
    }));
    this.head.textContent = String(version);
    return stopped;
  }

  /** From the server into the cell that changes. */
  private async deliver(to: PersonKey, kept: LogEntry, stopped: Flight | null): Promise<void> {
    const { flights, places, log, covers, persons, top } = this.options;
    const from = places.inLog(log.lineOf(kept));
    if (stopped !== null) flights.remove(stopped);
    log.see(kept);
    const color = this.color_of(kept.key);
    await flights.fly({
      from,
      to: places.inSheet(to, kept.row, kept.col),
      color,
      text: String(kept.content ?? ""),
      goesOn: stopped !== null,
    });
    const { grid } = persons[to];
    covers[to].land(kept.row, kept.col, kept.content);
    if (grid === undefined) return;
    covers[to].draw(grid);
    const place = { row: top + kept.row, col: kept.col };
    grid.highlightCells([
      {
        sheet: SHEET,
        start: place,
        end: place,
        color: `${this.color_of(kept.key)}${HIGHLIGHT_ALPHA}`,
      },
    ]);
    setTimeout(() => {
      // The plan may have been loaded again, into another grid.
      if (persons[to].grid === grid) grid.highlightCells(null);
    }, HIGHLIGHT_MS);
  }

  private land(): void {
    this.under_way -= 1;
    if (this.under_way === 0) this.uncover();
    this.options.onLanded();
  }

  private color_of(key: PersonKey): string {
    return colorsOf(this.options.section)(`--of-${key}`);
  }
}

/* ── Ana at work ────────────────────────────────────────────────────── */

const ANA_EVERY_MS = 2_600;
/** So long after the reader's last move she goes on. */
const ANA_AWAKE_MS = 30_000;
const ANA_STEPS = [5, -4, 6, 3, -5, 8] as const;

/** Ana works while somebody looks, until the reader uses her sheet. */
function keep_ana_busy(section: HTMLElement, sheet: HTMLElement, ana: Person, top: number): void {
  let is_seen = false;
  let last_touch = 0;
  let turn = 0;
  const touch = (): void => {
    last_touch = performance.now();
  };
  new IntersectionObserver(
    (entries) => {
      is_seen = entries.at(-1)?.isIntersecting ?? false;
      touch();
    },
    { threshold: 0.4 },
  ).observe(section);
  for (const event of ["pointermove", "keydown", "pointerdown"]) {
    section.addEventListener(event, touch, { passive: true });
  }
  const work = setInterval(() => {
    const { grid } = ana;
    if (!is_seen || document.hidden || performance.now() - last_touch > ANA_AWAKE_MS) return;
    if (grid === undefined) return;
    // Every second line, and after three turns the lines between them.
    const line = ((turn * 2) % LINES.length) + (Math.floor(turn / 3) % 2);
    const address = cellAt(SHEET, top + 1 + line, HERS_COLUMN);
    const step = ANA_STEPS[turn % ANA_STEPS.length] ?? 0;
    const next = Math.max(0, Number(grid.store.getCell(address).resolved) + step);
    turn += 1;
    grid.applyTransaction({ patches: [entry(SHEET, address.row, address.col, next)] });
  }, ANA_EVERY_MS);
  // A click, not a pointer that goes down: a finger that scrolls past doesn't use the sheet.
  for (const event of ["click", "keydown"]) {
    sheet.addEventListener(event, () => clearInterval(work), { capture: true, once: true });
  }
}

/* ── The scene ──────────────────────────────────────────────────────── */

const in_changes = (number: number): string => `${number} ${number === 1 ? "change" : "changes"}`;

function state_in_words(
  { mine, hers }: Readonly<Record<PersonKey, Person>>,
  is_online: boolean,
  is_idle: boolean,
): string {
  const of_hers = hers.sheet.unsentCount;
  const for_her = hers.sheet.unseenCount;
  if (!is_online) {
    return of_hers + for_her === 0
      ? "Ana has no connection."
      : `Waiting: ${in_changes(of_hers)} from Ana, ${in_changes(for_her)} for her.`;
  }
  const is_equal =
    is_idle &&
    mine.sheet.version === hers.sheet.version &&
    mine.sheet.unsentCount + of_hers === 0;
  return is_equal ? "Both have it." : "On its way.";
}

export const startPeople: StartScene = async (section) => {
  const hosts = {
    mine: part<HTMLElement>(section, "#mine"),
    hers: part<HTMLElement>(section, "#hers"),
  };
  const way = part<HTMLElement>(section, ".way");
  const covering = part<HTMLElement>(section, ".covers");
  const waits = part(section, "[data-waits]");
  const plug = part<HTMLButtonElement>(section, "[data-plug]");
  const top = pageRowOf(hosts.mine);
  const column_width = (): number => pageColumns(section.clientWidth).column;
  const first = await firstDocument(hosts.mine, top, column_width());
  const server = new PageServer(first);

  const places = new ScenePlaces(section, hosts);
  const flights = createFlights(section, part(section, ".flights"));
  const waiting = new WaitingEdits(way, places, flights);
  const covers = {
    mine: new SheetCover("mine", places, covering, top),
    hers: new SheetCover("hers", places, covering, top),
  };
  let is_online = true;
  /** Set once both windows are open; they report their first states before that. */
  let courier: Courier | undefined;

  const open_window = (key: PersonKey, start: CellAddress): Promise<Person> =>
    Person.open({
      key,
      host: hosts[key],
      server,
      top,
      start,
      columnWidth: column_width,
      theme: () => ({
        ...pageGridTheme({ night: key === "hers" && !is_online }),
        headerHeight: 0,
        rowHeaderWidth: 0,
      }),
      onState: () => tell(),
      onOwnEdit(edit, shown) {
        // One's own number shows at once.
        covers[key].land(edit.row, edit.col, shown);
        if (key === "hers" && !is_online) {
          const ink = colorsOf(section)("--ink");
          void waiting.park(edit, ink);
        }
      },
      onChange: (grid) => covers[key].draw(grid),
    });
  const tell = (): void => {
    if (courier === undefined) return;
    courier.look();
    waits.textContent = state_in_words(persons, is_online, courier.isIdle);
  };
  const persons = {
    mine: await open_window("mine", cellAt(SHEET, top + 1, MINE_COLUMN)),
    hers: await open_window("hers", cellAt(SHEET, top + 3, HERS_COLUMN)),
  };
  const carrier = new Courier({
    section,
    top,
    places,
    flights,
    waiting,
    log: new ServerLog(way),
    covers,
    persons,
    isOnline: () => is_online,
    onLanded: tell,
  });
  courier = carrier;
  server.subscribe((operation) => void carrier.carry(operation));
  carrier.uncover();

  plug.addEventListener("click", () => {
    const { hers } = persons;
    is_online = !is_online;
    if (is_online) void carrier.catchUp();
    hers.sheet.setConnected(is_online);
    plug.textContent = is_online ? "Pull Ana’s plug" : "Put it back in";
    plug.setAttribute("aria-pressed", String(!is_online));
    section.toggleAttribute("data-offline", !is_online);
    hers.followTheme();
    tell();
  });
  keep_ana_busy(section, hosts.hers, persons.hers, top);

  onThemeChange(() => {
    persons.mine.followTheme();
    persons.hers.followTheme();
  });
  for (const key of ["mine", "hers"] as const) {
    new ResizeObserver(() => {
      persons[key].fitColumns();
      const { grid } = persons[key];
      if (grid !== undefined) covers[key].draw(grid);
    }).observe(hosts[key]);
  }
  tell();
};
