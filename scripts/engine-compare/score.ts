import { EngineProcess } from "./engine-process.js";
import { cellName } from "./observe.js";
import type { RecordedCase, RecordedRow } from "./recordings.js";
import type { AreaReading } from "./types.js";

/** From best to worst, so a later one is worse. */
export const OUTCOMES = [
  "identical",
  "rounding",
  "accepted, refused by Excel",
  "different",
  "crash",
  "hang",
] as const;
type Outcome = (typeof OUTCOMES)[number];

type Cause =
  | "wrong value"
  | "error for a value"
  | "value for an error"
  | "other error"
  | "shape"
  | "refused"
  | "earlier step refused";

/** Raise this when a build can get another score for the same row, so stored scores are made again. */
export const SCORE_RULES = 3;

export interface RowScore {
  outcome: Outcome;
  /** The largest distance of a number from Excel's, in steps of the last binary digit. */
  distance: number;
  /** What the engine shows, for a row that isn't identical. */
  shown: string;
  /** Why the row is different, told by its first cell that is. */
  cause?: Cause;
}

const RELATIVE_ROUNDING = 1e-9;
/** Two results this small are both what is left of a subtraction that should give 0. */
const NEAR_ZERO = 1e-15;
const DECIMAL_NUMBER = /-?\d+\.\d+(?:E[-+]?\d+)?/g;
const CELLS_SHOWN = 12;
const PATIENT_TIMEOUT_MS = 60_000;

/** The number of doubles between two numbers. */
function binary_distance(left: number, right: number): number {
  const place = (value: number) => {
    const bits = new BigInt64Array(Float64Array.of(value).buffer)[0] ?? 0n;
    return bits < 0n ? -(bits & 0x7fff_ffff_ffff_ffffn) : bits;
  };

  const between = place(left) - place(right);
  return Number(between < 0n ? -between : between);
}

function is_rounding(left: number, right: number): boolean {
  const largest = Math.max(Math.abs(left), Math.abs(right));
  return largest < NEAR_ZERO || Math.abs(left - right) <= RELATIVE_ROUNDING * largest;
}

/** The outcome for one cell; a text counts as rounding when only its decimal numbers do. */
function score_cell(excel: string | null, shown: string | null): Omit<RowScore, "shown"> {
  if (excel === shown) return { outcome: "identical", distance: 0 };
  const different = { outcome: "different" as const, distance: 0 };
  if (excel === null || shown === null) return different;
  const [left, right] = [Number(excel), Number(shown)];

  if (Number.isFinite(left) && Number.isFinite(right)) {
    if (!is_rounding(left, right)) return different;
    return { outcome: "rounding", distance: binary_distance(left, right) };
  }

  if (!excel.startsWith('"') || !shown.startsWith('"')) return different;
  const expected = excel.match(DECIMAL_NUMBER) ?? [];
  const actual = shown.match(DECIMAL_NUMBER) ?? [];
  const same_text = excel.replace(DECIMAL_NUMBER, "#") === shown.replace(DECIMAL_NUMBER, "#");
  if (!same_text || expected.length === 0) return different;
  const pairs = expected.map((text, index) => [Number(text), Number(actual[index])] as const);
  if (!pairs.every(([a, b]) => is_rounding(a, b))) return different;

  return {
    outcome: "rounding",
    distance: Math.max(...pairs.map(([a, b]) => binary_distance(a, b))),
  };
}

export function isWorse(a: RowScore, b: RowScore): boolean {
  const [left, right] = [OUTCOMES.indexOf(a.outcome), OUTCOMES.indexOf(b.outcome)];
  return left === right ? a.distance > b.distance : left > right;
}

function cause_of(excel: string | null, shown: string | null): Cause {
  const [expected, actual] = [excel, shown].map((fact) => fact?.startsWith("#") ?? false);
  if (expected && actual) return "other error";
  if (actual) return "error for a value";
  return expected ? "value for an error" : "wrong value";
}

/** Excel doesn't tell a result of one cell from an array of one, so neither side's counts. */
function spill_of(range: string | undefined): string | undefined {
  const [first, last = first] = range?.split(":") ?? [];
  return first === last ? undefined : range;
}

function score_row(row: RecordedRow, reading: AreaReading): RowScore {
  if (row.refused || reading.refused) {
    if (row.refused === reading.refused) return { outcome: "identical", distance: 0, shown: "" };
    const shown = Object.values(reading.values)[0] ?? "blank";
    return row.refused
      ? { outcome: "accepted, refused by Excel", distance: 0, shown }
      : { outcome: "different", distance: 0, shown: "refused", cause: "refused" };
  }

  if (reading.notDone !== undefined) {
    const cause = "earlier step refused";
    return { outcome: "different", distance: 0, shown: reading.notDone, cause };
  }

  let worst: RowScore = { outcome: "identical", distance: 0, shown: "" };
  let cause: Cause | undefined;
  const cells: string[] = [];

  for (const [down, line] of row.values.entries()) {
    for (const [right, excel] of line.entries()) {
      const label = `${row.sheet}!${cellName(row.row + down, row.col + right)}`;
      const shown = reading.values[label] ?? null;
      const score = { ...score_cell(excel, shown), shown: "" };
      if (cells.length < CELLS_SHOWN) cells.push(shown ?? "blank");
      if (isWorse(score, worst)) worst = score;
      const both_show = excel !== null && shown !== null;
      if (score.outcome === "different" && both_show) cause ??= cause_of(excel, shown);
    }
  }

  if (row.comparesSpill && spill_of(reading.spill) !== spill_of(row.spill)) {
    worst = { ...worst, outcome: "different" };
    // One error in place of an array is an error, not another shape.
    if (cause === undefined || cause === "wrong value") cause = "shape";
    cells.push(`spills ${reading.spill ?? "nowhere"}`);
  }

  if (worst.outcome === "identical") return worst;
  if (worst.outcome === "different") worst.cause = cause ?? "wrong value";
  return { ...worst, shown: cells.join(" ") };
}

/** Scores `rows` of one case; after a crash or a hang, the rows that stand alone go on. */
async function score_rows(
  engine: EngineProcess,
  recorded: RecordedCase,
  rows: readonly RecordedRow[],
  scores: Map<string, RowScore>,
  timeout_ms?: number,
): Promise<void> {
  const { setup, steps, independent } = recorded;
  const own = independent ? rows.flatMap(({ step }) => steps[step] ?? []) : steps;
  const areas = rows.map(({ step, sheet, row, col, values }, index) => ({
    step: setup.length + (independent ? index : step),
    sheet,
    rect: { row, col, rows: values.length, cols: values[0]?.length ?? 1 },
  }));

  const request = { steps: [...setup, ...own], details: [], checks: [], window: true, areas };
  const { readings = [], unfit, failure } = await engine.run(request, timeout_ms);
  if (unfit) {
    const { id = "a case", text = "" } = rows[readings.length] ?? {};
    throw new Error(`${id} can't be scored, because ${unfit}. ${text}`);
  }

  for (const [index, reading] of readings.entries()) {
    const row = rows[index];
    if (row) scores.set(row.id, score_row(row, reading));
  }

  if (!failure) return;
  const left = rows.slice(readings.length);

  if (failure.step < 0 && independent && left.length > 1) {
    // The process ended without saying where, so the halves tell.
    const middle = Math.ceil(left.length / 2);
    await score_rows(engine, recorded, left.slice(0, middle), scores);
    await score_rows(engine, recorded, left.slice(middle), scores);
    return;
  }

  if (failure.kind === "hang" && timeout_ms === undefined) {
    // On a busy machine a slow formula passes the limit in one build and not in the other.
    await score_rows(engine, recorded, left, scores, PATIENT_TIMEOUT_MS);
    return;
  }

  const failed = independent ? 1 : left.length;
  const outcome: Outcome = failure.kind === "hang" ? "hang" : "crash";

  for (const { id } of left.slice(0, failed)) {
    scores.set(id, { outcome, distance: 0, shown: failure.message });
  }

  if (left.length > failed) await score_rows(engine, recorded, left.slice(failed), scores);
}

/** Scores every recorded row with the build in `directory`, on `jobs` processes. */
export async function scoreBuild(
  directory: string,
  cases: readonly RecordedCase[],
  jobs: number,
  timeout_ms: number,
): Promise<Map<string, RowScore>> {
  const scores = new Map<string, RowScore>();
  let next = 0;
  await Promise.all(
    Array.from({ length: jobs }, async () => {
      const engine = new EngineProcess(directory, timeout_ms);
      for (let made = cases[next++]; made; made = cases[next++]) {
        await score_rows(engine, made, made.rows, scores);
      }

      engine.stop();
    }),
  );

  return scores;
}
