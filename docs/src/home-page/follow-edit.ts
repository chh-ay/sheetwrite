/**
 * "Follow your edit": one large number, and all that comes of it on one line.
 * The number is the units of the West in the first sheet; the reader types or
 * drags it, and sees what the engine, the app and the server do with it.
 */
import { type CellValue, createGrid, type Grid } from "@sheetwrite/core";

import { type FirstSheet, HOME_SHEET } from "./first-sheet.js";
import { cellAt, clamp, entry, inWords, isStill, part, showInBar } from "./page-sheet.js";
import {
  cellName,
  cellOf,
  isFormula,
  moveFormula,
  PLAN_COLUMNS,
  PLAN_FORMULAS,
  PLAN_ROWS,
  WEST_UNITS,
} from "./plan.js";

const FIRST_STEP_MS = 60;
const STEP_MS = 420;
const ROLL_MS = 500;
/** So many pixels of dragging are one unit. */
const DRAG_PX = 4;
const DRAG_START_STEPS = 2;
const MOST = 9_999;
const MOST_DIGITS = 4;
/** After this pause in typing the number is written into the sheet. */
const PAUSE_MS = 1_200;
const LARGEST_NUMBER_PX = 256;
const NUMBER_ROOM_PX = 800;
const FEWEST_DIGITS = 3;
const TRIAL_ROWS = 10;
const TRIAL_COLUMN_PX = 60;
const SHIFT_STEP = 10;
const ARROW_STEPS: Readonly<Record<string, number>> = { ArrowUp: 1, ArrowDown: -1 };

const dollars = (value: number): string => `$${Math.round(value).toLocaleString("en-US")}`;
const text_of = (value: CellValue | null): string =>
  value?.kind === "formula"
    ? value.src
    : value?.kind === "literal"
      ? String(value.value ?? "empty")
      : "empty";

/** Counts an amount up or down to its new value. */
class RollingAmount {
  private shown: number | undefined;

  constructor(private readonly element: HTMLElement) {}

  roll(to: number): void {
    const from = this.shown ?? to;
    this.shown = to;
    if (isStill() || from === to) {
      this.element.textContent = dollars(to);
      return;
    }
    const begin = performance.now();
    const tick = (time: number): void => {
      // A newer amount took over.
      if (this.shown !== to) return;
      const rest = Math.max(0, 1 - (time - begin) / ROLL_MS) ** 3;
      this.element.textContent = dollars(to + (from - to) * rest);
      if (rest > 0) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }
}

/** The plan in a small hidden sheet, where a number is tried while it is typed or dragged. */
class Trial {
  private constructor(private readonly grid: Grid) {}

  static async open(holder: HTMLElement, sheet: FirstSheet, signal: AbortSignal): Promise<Trial> {
    const grid = await createGrid(holder, {
      signal,
      workbook: {
        activeSheet: HOME_SHEET,
        sheets: [
          {
            id: HOME_SHEET,
            name: "Trial",
            rowCount: TRIAL_ROWS,
            columns: Array.from({ length: PLAN_COLUMNS }, (_, col) => ({
              key: `c${col}`,
              header: "",
              width: TRIAL_COLUMN_PX,
            })),
          },
        ],
      },
    });
    grid.applyRemoteOperations(
      PLAN_ROWS.flatMap((line, row) =>
        line.map((_, col) => {
          const input = sheet.inputAt(sheet.planCell(row, col));
          return entry(
            HOME_SHEET,
            row,
            col,
            isFormula(input) ? moveFormula(input, -sheet.planRow) : input,
          );
        }),
      ),
    );
    return new Trial(grid);
  }

  valueAt(row: number, col: number): number {
    return Number(this.grid.store.getCell(cellAt(HOME_SHEET, row, col)).resolved);
  }

  /** Writes the number of units, and says how long its formulas took. */
  recalculate(units: number): { ms: number; formulas: number } {
    const results = (): number[] => PLAN_FORMULAS.map(({ row, col }) => this.valueAt(row, col));
    const before = results();
    const begin = performance.now();
    this.grid.applyRemoteOperations([entry(HOME_SHEET, WEST_UNITS.row, WEST_UNITS.col, units)]);
    const ms = performance.now() - begin;
    return { ms, formulas: results().filter((each, index) => each !== before[index]).length };
  }

  destroy(): void {
    this.grid.destroy();
  }
}

class FollowedEdit {
  private readonly number: HTMLInputElement;
  private readonly steps: readonly HTMLElement[];
  private readonly revenue: RollingAmount;
  private readonly total: RollingAmount;
  private trial: Trial | undefined;
  /** Gives up a trial that ends while its grid starts. */
  private trial_start: AbortController | undefined;
  private tried: number | undefined;
  private pause: number | undefined;
  private waiting: number[] = [];
  private version = 1;

  constructor(
    private readonly section: HTMLElement,
    private readonly sheet: FirstSheet,
  ) {
    this.number = part(section, "[data-hero]");
    this.steps = Array.from(section.querySelectorAll<HTMLElement>("[data-step]")).toSorted(
      (a, b) => Number(a.dataset.step) - Number(b.dataset.step),
    );
    this.revenue = new RollingAmount(part(section, '[data-follow="D3"]'));
    this.total = new RollingAmount(part(section, '[data-follow="D6"]'));
    sheet.onTimed = (ms, formulas) => this.say_quick(ms, formulas);
    this.follow_sheet();
    this.listen_to_keys();
    this.listen_to_pointer();
    this.time_once();
  }

  private get units(): number {
    return Number(this.sheet.valueAt(this.sheet.west));
  }

  private plan_value(row: number, col: number): number {
    return (
      this.trial?.valueAt(row, col) ?? Number(this.sheet.valueAt(this.sheet.planCell(row, col)))
    );
  }

  private say_quick(ms: number, formulas: number): void {
    part(this.section, "[data-quick]").textContent = inWords(ms);
    part(this.section, "[data-quick-what]").textContent =
      `to recalculate ${formulas} formulas, in your browser`;
  }

  /** A long number gets smaller, so that it stays in its cell. */
  private fit(): void {
    const digits = Math.max(FEWEST_DIGITS, this.number.value.length);
    const size = Math.round(Math.min(LARGEST_NUMBER_PX, NUMBER_ROOM_PX / digits));
    this.number.style.setProperty("--fit", `${size}px`);
  }

  private show_units(units: number): void {
    this.number.value = String(units);
    this.fit();
  }

  private show_bars(changed_row?: number): void {
    const bars = Array.from(this.section.querySelectorAll<HTMLElement>("[data-bar]"));
    const values = bars.map((_, index) => this.plan_value(index + 1, PLAN_COLUMNS - 1));
    const most = Math.max(...values, 1);
    for (const [index, bar] of bars.entries()) {
      bar.style.setProperty("--part", String(Math.max(0, values[index] ?? 0) / most));
      bar.classList.toggle("now", index + 1 === changed_row);
    }
  }

  /** What the edit changes in the sheet, one step after the other. */
  private sheet_steps(changed_row?: number): (() => void)[] {
    return [
      () => this.revenue.roll(this.plan_value(WEST_UNITS.row, PLAN_COLUMNS - 1)),
      () => this.total.roll(this.plan_value(PLAN_ROWS.length - 1, PLAN_COLUMNS - 1)),
      () => this.show_bars(changed_row),
    ];
  }

  private show_sheet(changed_row?: number): void {
    for (const step of this.sheet_steps(changed_row)) step();
  }

  private follow_sheet(): void {
    this.sheet.onPlanChange((event) => {
      if (event === null) {
        this.show_sheet();
        for (const formula of this.section.querySelectorAll<HTMLElement>("[data-formula]")) {
          const { row, col } = cellOf(formula.dataset.formula ?? "");
          formula.textContent = String(this.sheet.inputAt(this.sheet.planCell(row, col)));
        }
      }
      if (document.activeElement !== this.number) this.show_units(this.units);
      const last = event?.changes.at(-1);
      if (last === undefined || event?.source === "remote") return;
      this.tell(
        cellName(last.addr),
        last.addr.row - this.sheet.planRow,
        text_of(last.oldValue),
        text_of(last.newValue),
      );
    });
  }

  private dim(): void {
    for (const step of this.steps) step.classList.remove("lit");
  }

  /** Lights the steps of an edit one after the other: the sheet, then the app, then the server. */
  private tell(name: string, plan_row: number, was: string, is: string): void {
    this.version += 1;
    const { version } = this;
    const run = [
      ...this.sheet_steps(plan_row),
      () => {
        const before = document.createElement("span");
        before.className = "was";
        before.textContent = was;
        part(this.section, "[data-heard]").replaceChildren(name, before, is);
      },
      () => {
        part(this.section, "[data-past]").textContent = `Version ${version - 1}`;
        part(this.section, "[data-version]").textContent = `Version ${version}`;
      },
    ];
    for (const timer of this.waiting) window.clearTimeout(timer);
    this.waiting = [];
    this.dim();
    for (const [index, step] of run.entries()) {
      const light = (): void => {
        step();
        this.steps[index]?.classList.add("lit");
      };
      if (isStill()) light();
      else this.waiting.push(window.setTimeout(light, FIRST_STEP_MS + index * STEP_MS));
    }
  }

  private async start_trial(): Promise<void> {
    const start = new AbortController();
    this.trial_start = start;
    try {
      this.trial = await Trial.open(part(this.section, ".trial"), this.sheet, start.signal);
      this.show_trial();
    } catch (error) {
      if (!start.signal.aborted) throw error;
    }
  }

  private end_trial(): void {
    this.trial_start?.abort();
    this.trial_start = undefined;
    this.trial?.destroy();
    this.trial = undefined;
    this.tried = undefined;
  }

  /**
   * While the number is typed or dragged, all that follows from it runs along
   * on the trial sheet. The edit comes at the end: one step for Undo, and one
   * change that the app hears.
   */
  private preview(units: number): void {
    if (units === (this.tried ?? this.units)) return;
    if (this.tried === undefined) this.dim();
    this.tried = units;
    if (this.trial_start === undefined) void this.start_trial();
    else this.show_trial();
  }

  private show_trial(): void {
    if (this.trial === undefined || this.tried === undefined) return;
    const { ms, formulas } = this.trial.recalculate(this.tried);
    this.say_quick(ms, formulas);
    this.show_sheet(WEST_UNITS.row);
  }

  private settle(): void {
    window.clearTimeout(this.pause);
    const units = this.tried;
    if (units === undefined) return;
    this.end_trial();
    this.sheet.markEditStart();
    if (units === this.units) this.show_sheet();
    else this.sheet.enter(this.sheet.west, units);
  }

  private type(units: number): void {
    this.preview(units);
    window.clearTimeout(this.pause);
    this.pause = window.setTimeout(() => this.settle(), PAUSE_MS);
  }

  private listen_to_keys(): void {
    const { number } = this;
    number.addEventListener("input", () => {
      number.value = number.value.replaceAll(/\D/g, "").slice(0, MOST_DIGITS);
      this.fit();
      if (number.value !== "") this.type(Number(number.value));
    });
    number.addEventListener("focus", () => showInBar(this.sheet.barCell(this.sheet.west)));
    number.addEventListener("blur", () => {
      this.settle();
      this.show_units(this.units);
    });
    number.addEventListener("keydown", (event) => {
      if (event.key === "Enter") number.blur();
      const step = ARROW_STEPS[event.key];
      if (step === undefined) return;
      event.preventDefault();
      const units = (this.tried ?? this.units) + step * (event.shiftKey ? SHIFT_STEP : 1);
      this.show_units(clamp(units, 0, MOST));
      this.type(Number(number.value));
    });
  }

  /** Press and move: the number runs along. Press and let go: it waits for another one. */
  private listen_to_pointer(): void {
    const { number } = this;
    const hero = part<HTMLElement>(this.section, ".hero");
    let press: { id: number; x: number; from: number; moved: boolean } | undefined;
    hero.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      press = { id: event.pointerId, x: event.clientX, from: this.units, moved: false };
    });
    window.addEventListener("pointermove", (event) => {
      if (press === undefined || event.pointerId !== press.id) return;
      const steps = Math.round((event.clientX - press.x) / DRAG_PX);
      if (!press.moved) {
        if (Math.abs(steps) < DRAG_START_STEPS) return;
        press.moved = true;
        number.blur();
        press.from = this.units;
        hero.setPointerCapture(press.id);
      }
      this.preview(clamp(press.from + steps, 0, MOST));
      this.show_units(this.tried ?? this.units);
    });
    const release = (event: PointerEvent): void => {
      if (press === undefined || event.pointerId !== press.id) return;
      const { moved } = press;
      press = undefined;
      if (moved) {
        this.settle();
      } else if (event.type === "pointerup") {
        number.focus({ preventScroll: true });
        number.select();
      }
    };
    window.addEventListener("pointerup", release);
    window.addEventListener("pointercancel", release);
  }

  /** The time shows from the start: the trial sheet recalculates once, when nothing else is to do. */
  private time_once(): void {
    const later = window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, STEP_MS));
    later(async () => {
      if (this.trial_start !== undefined || this.version > 1) return;
      await this.start_trial();
      // The reader may have begun to type or drag meanwhile: the trial is theirs then.
      if (this.trial === undefined || this.tried !== undefined) return;
      const { ms, formulas } = this.trial.recalculate(this.units + 1);
      this.say_quick(ms, formulas);
      this.end_trial();
    });
  }
}

export function followEdit(section: HTMLElement, sheet: FirstSheet): void {
  new FollowedEdit(section, sheet);
}
