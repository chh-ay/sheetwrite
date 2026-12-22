import type * as Engine from "../../packages/wasm/loader.js";
import type { EngineInstance } from "../../packages/wasm/loader.js";
import { CaseDriver } from "./driver.js";
import { xlsxRoundTrip } from "./formula-text.js";
import { cellAddress, cellFact, cellName, readCells } from "./observe.js";
import {
  type AreaReading,
  ASPECTS,
  type Aspect,
  type CaseRun,
  type CheckName,
  type Facts,
  type Failure,
  type Inconsistency,
  type Observation,
  type ReadArea,
  type Step,
  type StepOp,
} from "./types.js";

/** The state an undo or a redo must bring back. */
const RESTORED: readonly Aspect[] = ["values", "spills", "blocked", "saved", "names"];
const CALCULATED: readonly Aspect[] = ["values", "spills"];
/** Edits that leave every cell where it was, so a changed value means a recalculation. */
const IN_PLACE: ReadonlySet<StepOp> = new Set(["write", "clear", "tick", "name", "removeName"]);
/** Steps that change what the workbook shows but are not in its history. */
const OUTSIDE_HISTORY: ReadonlySet<StepOp> = new Set([
  "write",
  "clear",
  "links",
  "hide",
  "blockers",
  "iterate",
  "tick",
  "transfer",
]);
/** Facts one check keeps at a step; the number of the rest is kept, so builds still differ by it. */
const KEPT_PER_CHECK = 50;
const SINGLE_READS = 40;
const RANDOM_FUNCTION = /\bRAND(?:BETWEEN|ARRAY)?\(/i;
const CLOCK_FUNCTION = /\b(?:NOW|TODAY)\(/i;
const PREVIEW_OK = "0";
const ITERATIONS = 100;
const ITERATION_CHANGE = 0.001;

const EMPTY: Observation = {
  values: {},
  spills: {},
  formats: {},
  blocked: {},
  saved: {},
  names: {},
  pivots: {},
  circular: {},
  changed: {},
  returns: {},
};

/** The labels at which two sets of facts differ. */
export function differingLabels(left: Facts, right: Facts): string[] {
  return [...new Set([...Object.keys(left), ...Object.keys(right)])].filter(
    (label) => left[label] !== right[label],
  );
}

function hash_observation(observation: Observation): string[] {
  return ASPECTS.map((aspect) => {
    const facts = observation[aspect];
    const lines = Object.keys(facts)
      .sort()
      .map((label) => `${label}\u0000${facts[label]}`);
    return Bun.hash(lines.join("\u0001")).toString(36);
  });
}

interface Edit {
  before: Observation;
  after: Observation;
}

/** What a run records beyond the hashes. */
export interface CaseWishes {
  /** The steps to give the full observation of. */
  details: ReadonlySet<number>;
  checks: ReadonlySet<CheckName>;
  /** Whether the values may come from a window read. */
  window: boolean;
}

/** Runs one case on one engine instance and records what it shows after each step. */
export class CaseRunner {
  private readonly driver: CaseDriver;
  private readonly inconsistencies: Inconsistency[] = [];
  private readonly run: CaseRun = {
    hashes: [],
    details: {},
    inconsistencies: this.inconsistencies,
    partlyRead: 0,
    called: [],
  };

  private readonly repeatable: boolean;
  private current = EMPTY;
  private step = 0;
  /** The states around each edit in the history; undefined once another step changed them. */
  private undone: (Edit | undefined)[] = [];
  private done: (Edit | undefined)[] = [];

  constructor(
    private readonly module: typeof Engine,
    private readonly engine: EngineInstance,
    private readonly steps: readonly Step[],
    private readonly wanted: CaseWishes,
  ) {
    this.driver = new CaseDriver(module, engine, wanted.window);
    this.repeatable = is_repeatable(steps);
  }

  runAll(): CaseRun {
    try {
      for (const [index, step] of this.steps.entries()) {
        this.step = index;
        this.apply(step);
      }

      this.step = this.steps.length;
      this.check_end_state();
      this.driver.free();
    } catch (error) {
      this.run.failure = failure_of(error, this.step);
    }

    this.run.partlyRead = this.driver.partlyRead;

    return this.run;
  }

  private apply(step: Step): void {
    const before = this.current;
    const preview = this.repeatable && this.checks("preview") ? this.preview_of(step) : undefined;
    const depth = this.driver.undoDepth;
    this.driver.apply(step);
    this.current = this.driver.observe();
    this.run.hashes.push(hash_observation(this.current));
    if (this.wanted.details.has(this.step)) this.run.details[this.step] = this.current;
    if (preview !== undefined) this.check_preview(step, preview);
    if (this.checks("report") && IN_PLACE.has(step.op)) this.check_report(step, before);
    this.track_history(step, before, depth);
    if (this.checks("reload") && this.is_settled()) this.check_rebuilt("reload");
  }

  private checks(check: CheckName): boolean {
    return this.wanted.checks.has(check);
  }

  private track_history(step: Step, before: Observation, depth: number): void {
    if (step.op === "undo") {
      if (this.done.length === 0) return;
      const edit = this.done.pop();
      this.undone.push(edit);
      if (edit && this.is_loaded()) this.compare("undo", edit.before, RESTORED);
    } else if (step.op === "redo") {
      if (this.undone.length === 0) return;
      const edit = this.undone.pop();
      this.done.push(edit);
      if (edit && this.is_loaded()) this.compare("redo", edit.after, RESTORED);
    } else if (this.driver.undoDepth > depth) {
      this.done.push({ before, after: this.current });
      this.undone = [];
    } else if (OUTSIDE_HISTORY.has(step.op)) {
      // The states recorded so far no longer say what an undo must show. A new
      // store has no history.
      const count = step.op === "transfer" ? 0 : undefined;
      this.done = new Array(count ?? this.done.length).fill(undefined);
      this.undone = new Array(count ?? this.undone.length).fill(undefined);
    }
  }

  private compare(check: CheckName, expected: Observation, aspects: readonly Aspect[]): void {
    if (!this.repeatable || !this.checks(check)) return;
    for (const aspect of aspects) this.compare_facts(check, expected[aspect], this.current[aspect]);
  }

  /** Records every place where `actual` differs. */
  private compare_facts(check: CheckName, expected: Facts, actual: Facts): void {
    const found = differingLabels(expected, actual).map((label) => ({
      where: label,
      expected: expected[label] ?? "nothing",
      actual: actual[label] ?? "nothing",
    }));

    this.record(check, found);
  }

  private record(check: CheckName, found: readonly Omit<Inconsistency, "step" | "check">[]): void {
    const { step } = this;

    for (const fact of found.slice(0, KEPT_PER_CHECK)) {
      this.inconsistencies.push({ step, check, ...fact });
    }

    if (found.length > KEPT_PER_CHECK) {
      const actual = `${found.length - KEPT_PER_CHECK} more places`;
      this.inconsistencies.push({ step, check, where: "", expected: "", actual });
    }
  }

  private check_report(step: Step, before: Observation): void {
    const missed = differingLabels(before.values, this.current.values).filter((label) => {
      const [sheet = "", address = ""] = label.split("!");
      const [row, col] = cellAddress(address);
      // The host knows the cells it wrote; the report is about the ones that followed.
      if (writes_cell(step, Number(sheet), row, col)) return false;
      return !this.driver.report.covers(Number(sheet), row, col);
    });

    const found = missed.map((label) => ({
      where: label,
      expected: `reported: ${before.values[label] ?? "nothing"} became ${this.current.values[label] ?? "nothing"}`,
      actual: "not reported",
    }));

    this.record("report", found);
  }

  /** The preview of a step that enters one formula, taken before it is entered. */
  private preview_of(step: Step): string | undefined {
    if (step.op !== "write" || step.cells.length !== 1 || step.cells[0]?.length !== 1) return;
    const [[input]] = step.cells as [[unknown]];
    if (typeof input !== "object" || input === null || !("f" in input)) return;
    return this.driver.preview(step.sheet, step.row, step.col, String(input.f));
  }

  private check_preview(step: Step, preview: string): void {
    if (step.op !== "write") return;
    const label = `${step.sheet}!${cellName(step.row, step.col)}`;
    // A blocked spill or a loop depends on the cells around the formula, which a preview leaves out.
    if (this.current.blocked[label] || Object.keys(this.current.circular).length > 0) return;
    // The engine refuses a formula outside the sheet, or on one that is gone.
    if (!(label in this.current.saved)) return;
    const [status, kind, number] = preview.split(" ");
    if (status !== PREVIEW_OK || kind !== "1") return;
    this.compare_facts(
      "preview",
      { [label]: number ?? "" },
      { [label]: this.current.values[label] ?? "nothing" },
    );
  }

  private check_end_state(): void {
    if (this.checks("reads")) this.check_reads();
    if (this.checks("xlsx")) this.check_xlsx_spelling();
    const settled = this.is_settled();
    if (settled && this.checks("storage")) this.check_rebuilt("storage");
    const shown = this.current;

    if (this.repeatable && this.checks("transfer")) {
      this.driver.apply({ op: "transfer" });
      this.current = this.driver.observe();
      this.compare("transfer", shown, [...RESTORED, "circular"]);
    }

    if (settled && this.checks("recalculate")) {
      // Turning iteration on and off calculates every formula of the workbook.
      for (const enabled of [true, false]) {
        this.driver.apply({
          op: "iterate",
          enabled,
          iterations: ITERATIONS,
          change: ITERATION_CHANGE,
        });
      }

      this.current = this.driver.observe();
      this.compare("recalculate", shown, CALCULATED);
    }
  }

  /**
   * Whether the saved cells and definitions decide every value: a loop keeps
   * values of earlier calculations, of two spills that meet the first one
   * entered wins, and a page that is not loaded has values nobody saved.
   */
  private is_settled(): boolean {
    return (
      this.repeatable &&
      this.driver.rebuildable &&
      this.is_loaded() &&
      Object.keys(this.current.circular).length === 0 &&
      Object.keys(this.current.blocked).length === 0
    );
  }

  private is_loaded(): boolean {
    return this.driver.liveSheets().every((sheet) => this.driver.isLoaded(sheet));
  }

  private check_rebuilt(check: "reload" | "storage"): void {
    const paged = this.driver.sheets.some(({ storage }) => storage === "paged");
    const other = paged ? "dense" : "paged";
    const rebuilt = this.driver.rebuilt(check === "storage" ? other : undefined);
    const shown = rebuilt.observe();
    rebuilt.free();

    for (const aspect of CALCULATED) {
      this.compare_facts(check, shown[aspect], this.current[aspect]);
    }
  }

  private check_reads(): void {
    const { store } = this.driver;
    for (const sheet of this.driver.liveSheets()) {
      const labels = Object.keys(this.current.values)
        .filter((label) => label.startsWith(`${sheet.index}!`))
        .slice(0, SINGLE_READS);
      const cells = labels.map((label) => cellAddress(label.slice(label.indexOf("!") + 1)));
      const batched: Facts = {};
      readCells(store, sheet, cells, batched);
      const single: Facts = {};

      for (const [index, [row, col]] of cells.entries()) {
        const cell = store.getCell(sheet.handle, row, col);
        const fact = cellFact(cell.kind, cell.num, cell.string);
        cell.free();
        if (fact !== undefined) single[labels[index] ?? ""] = fact;
      }

      this.compare_facts("reads", batched, single);
      const window = Object.fromEntries(
        labels.map((label) => [label, this.current.values[label] ?? ""]),
      );

      this.compare_facts("reads", errors_as_text(window), errors_as_text(batched));
    }
  }

  private check_xlsx_spelling(): void {
    for (const [label, fact] of Object.entries(this.current.saved)) {
      const formula = fact.replace(/ \(style \d+\)$/, "");
      if (!formula.startsWith("=") || this.engine.checkFormulaSyntax(formula)) continue;
      const read = xlsxRoundTrip(this.module, this.engine, formula);
      this.compare_facts("xlsx", { [label]: formula }, { [label]: read });
    }
  }
}

/** Runs the steps and reads only `areas`, which come in the order of their steps. */
export function readAreas(
  module: typeof Engine,
  engine: EngineInstance,
  steps: readonly Step[],
  areas: readonly ReadArea[],
): CaseRun {
  const readings: AreaReading[] = [];
  const run: CaseRun = {
    hashes: [],
    details: {},
    inconsistencies: [],
    partlyRead: 0,
    called: [],
    readings,
  };
  let current = 0;

  try {
    const driver = new CaseDriver(module, engine, true);
    for (const [index, step] of steps.entries()) {
      current = index;
      driver.apply(step);
      run.unfit = driver.notStored(step);

      for (let area = areas[readings.length]; !run.unfit && area?.step === index;) {
        run.unfit = driver.notReadable(area);
        if (!run.unfit) readings.push(driver.readArea(area));
        area = areas[readings.length];
      }

      if (run.unfit) break;
    }

    driver.free();
  } catch (error) {
    run.failure = failure_of(error, current);
  }

  return run;
}

/**
 * Whether the workbook alone decides its values, so that two calculations of
 * it agree: no random numbers, no clock that moves, and no iteration, which
 * goes on from the values of the last calculation.
 */
function is_repeatable(steps: readonly Step[]): boolean {
  const text = JSON.stringify(steps);
  const clock_moves = steps.some(({ op }) => op === "tick") && CLOCK_FUNCTION.test(text);
  const iterates = steps.some((step) => step.op === "iterate" && step.enabled);
  return !RANDOM_FUNCTION.test(text) && !clock_moves && !iterates;
}

function writes_cell(step: Step, sheet: number, row: number, col: number): boolean {
  if (step.op !== "write" && step.op !== "clear") return false;
  const {
    row: top,
    col: left,
    rows,
    cols,
  } = step.op === "clear"
    ? step.rect
    : { ...step, rows: step.cells.length, cols: step.cells[0]?.length ?? 0 };
  return step.sheet === sheet && row >= top && row < top + rows && col >= left && col < left + cols;
}

/** `facts` with `"#N/A"` as `#N/A`: the batched read gives an error as its text. */
function errors_as_text(facts: Facts): Facts {
  return Object.fromEntries(
    Object.entries(facts).map(([label, fact]) => [label, fact.replace(/^"(#[^"]*)"$/, "$1")]),
  );
}

function failure_of(error: unknown, step: number): Failure {
  const trapped = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
  const message = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
  return { kind: trapped ? "trap" : "exception", step, message };
}
