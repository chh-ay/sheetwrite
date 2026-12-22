import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { loadCorpus } from "./conformance/corpus.js";
import { CoreDriver, type CoreState, loadCore } from "./engine-compare/core-driver.js";
import { editCase } from "./engine-compare/edits.js";
import { seedCalls } from "./engine-compare/formulas.js";
import { lineCase, type PeerCase } from "./engine-compare/line-cases.js";
import { Random } from "./engine-compare/random.js";
import { differingLabels } from "./engine-compare/run-case.js";
import { withParts } from "./engine-compare/sheet-parts.js";
import { shrinkCase } from "./engine-compare/shrink.js";
import type { CellInput, Facts, Step, StepOp } from "./engine-compare/types.js";

/**
 * Runs generated edit sequences through core's own document, and checks it
 * against itself: undo must bring back the state before the edit, redo the one
 * after it, and a workbook opened from the save must show the same values.
 *
 *   bun scripts/core-edits.ts <core package> [--cases <n>] [--from <n>] [--out <file>] [--shrink] [--peer | --lines] [--parts]
 *
 * The file has one line for each case, with a hash of the state after every
 * step, so two builds are compared by their files. A case that could be checked
 * only in part, or not at all, says why there. With `--shrink` each kind of
 * fault in a case comes with the fewest steps that still show it; with a second
 * person, a step `undo` stands before the edit that is undone at the end.
 *
 * With `--peer` another person edits between an edit and its undo. The
 * document must then be the one in which only the other person edited, and a
 * copy that receives every operation must show the same after each step.
 *
 * With `--parts` the sheets also carry notes, merges, row settings, filters
 * and rules. Together with `--peer` the undone edit can then also move, insert
 * or delete rows and columns, while the other person works on other sheets.
 *
 * With `--lines` both people work on the rows of one sorted or filtered sheet,
 * and the rows it shows are compared as well.
 */
const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    cases: { type: "string", default: "1000" },
    from: { type: "string", default: "1" },
    seed: { type: "string", default: "1" },
    out: { type: "string", default: "test-results/core-edits/result.jsonl" },
    shrink: { type: "boolean", default: false },
    peer: { type: "boolean", default: false },
    lines: { type: "boolean", default: false },
    parts: { type: "boolean", default: false },
  },
});
const [folder] = positionals;
if (folder === undefined) throw new Error("usage: bun scripts/core-edits.ts <core package>");

const VOLATILE = /\b(?:RAND(?:BETWEEN|ARRAY)?|NOW|TODAY)\(/i;
const PLACES_KEPT = 4;

interface Fault {
  step: number;
  check: "undo" | "redo" | "reload" | "copy" | "refused" | "exception";
  aspect: string;
  where: string;
  expected: string;
  shown: string;
}

interface CaseResult {
  id: string;
  /** How core answered each step, with a hash of what it shows then. */
  steps: { answer: string; values: string; saved: string }[];
  faults: Fault[];
  /** What was not compared, and why; `unchecked` means nothing was. */
  partly?: string;
  unchecked?: string;
  /** The fewest steps that show each kind of fault, and what they show. */
  examples?: { steps: Step[]; fault: Fault }[];
  /** The edits of a case with a second person. */
  peer?: PeerCase;
}

const core = await loadCore(folder);
const seeds = seedCalls((await loadCorpus()).cases);
const hash = (facts: Facts) => Bun.hash(JSON.stringify(facts)).toString(36);

/**
 * Why the values of a case can't be compared: they change with every
 * calculation. Its saved document has none of them and is compared.
 */
function changing_values(steps: readonly Step[]): string | undefined {
  if (VOLATILE.test(JSON.stringify(steps))) return "values: random numbers or the clock";
  if (steps.some((step) => step.op === "iterate" && step.enabled)) return "values: iteration";
  return undefined;
}

/** Core refused an undo or redo that it had offered. */
function refusal(step: number, op: "undo" | "redo", answer: string | undefined): Fault {
  return {
    step,
    check: "refused",
    aspect: op,
    where: "",
    expected: "applied",
    shown: answer ?? "",
  };
}

/** Where the shown state is not the expected one. */
function state_faults(
  step: number,
  check: Fault["check"],
  expected: CoreState,
  shown: CoreState,
  aspects: readonly (keyof CoreState)[] = ["values", "saved"],
): Fault[] {
  return aspects.flatMap((aspect) =>
    differingLabels(expected[aspect], shown[aspect])
      .slice(0, PLACES_KEPT)
      .map((where) => ({
        step,
        check,
        aspect,
        where,
        expected: expected[aspect][where] ?? "nothing",
        shown: shown[aspect][where] ?? "nothing",
      })),
  );
}

function run_case(id: string, steps: readonly Step[]): CaseResult {
  const result: CaseResult = { id, steps: [], faults: [] };
  const changing = changing_values(steps);
  if (changing) result.partly = changing;
  const aspects = changing ? (["saved"] as const) : undefined;
  const undone: { before: CoreState; after: CoreState }[] = [];
  const done: { before: CoreState; after: CoreState }[] = [];
  const driver = new CoreDriver(core);
  let state = driver.observe();

  const compare = (step: number, check: Fault["check"], expected: CoreState, shown: CoreState) => {
    result.faults.push(...state_faults(step, check, expected, shown, aspects));
  };

  for (const [index, step] of steps.entries()) {
    const could_undo = driver.canUndo;
    const could_redo = driver.canRedo;
    let answer: string | undefined;

    try {
      answer = driver.apply(step);
      const before = state;
      state = driver.observe();

      const offered = step.op === "undo" ? could_undo : step.op === "redo" && could_redo;

      if ((step.op === "undo" || step.op === "redo") && offered && answer !== "applied") {
        // Core keeps a refused step, so the next undo or redo meets it again. Only one that is too
        // large is given up, sometimes with the steps before it, which ends what can be checked.
        result.faults.push(refusal(index, step.op, answer));
        compare(index, step.op, before, state);
        if (answer === "resource-limit") {
          result.partly = `steps after ${index}: ${step.op} given up as too large`;
          break;
        }
      } else if (step.op === "undo" && could_undo) {
        const edit = done.pop();
        if (edit) undone.push(edit);
        if (edit) compare(index, "undo", edit.before, state);
      } else if (step.op === "redo" && could_redo) {
        const edit = undone.pop();
        if (edit) done.push(edit);
        if (edit) compare(index, "redo", edit.after, state);
      } else if (answer === "applied") {
        done.push({ before, after: state });
        undone.length = 0;
      }

      if (answer === "applied") {
        compare(index, "reload", state, driver.reloaded());
      }
    } catch (error) {
      const shown = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
      const place = { aspect: step.op, where: "", expected: "" };
      result.faults.push({ step: index, check: "exception", ...place, shown });
      return result;
    }

    if (answer === undefined) continue;
    result.steps.push({ answer, values: hash(state.values), saved: hash(state.saved) });
  }

  driver.free();
  return result;
}

/** What two faults have in common that are the same problem. */
function fault_kind({ check, aspect, shown }: Fault): string {
  return check === "exception" ? `${check} ${shown}` : `${check} ${aspect}`;
}

/** A case of which nothing was compared. */
function unchecked_case(id: string, unchecked: string): CaseResult {
  return { id, steps: [], faults: [], unchecked };
}

async function shrunk(
  faults: readonly Fault[],
  steps_for: (fault: Fault) => Step[],
  run: (steps: readonly Step[]) => CaseResult,
) {
  const examples: { steps: Step[]; fault: Fault }[] = [];
  const seen = new Set<string>();

  for (const fault of faults) {
    const kind = fault_kind(fault);
    if (seen.has(kind)) continue;
    seen.add(kind);

    const found = async (candidate: Step[]) => {
      await core.start();
      return run(candidate).faults.find((other) => fault_kind(other) === kind);
    };

    const small = await shrinkCase(steps_for(fault), async (candidate) =>
      Boolean(await found(candidate)),
    );
    examples.push({ steps: small, fault: (await found(small)) ?? fault });
  }

  return examples;
}

/** Edits whose undo leaves no question of whose rows are whose. */
const PLAIN_EDITS: ReadonlySet<StepOp> = new Set(["write", "clear", "part"]);
/** Edits that give rows, columns or cells another place. */
const MOVING_EDITS: ReadonlySet<StepOp> = new Set(["insert", "delete", "moveAxis", "moveCells"]);
const PEER_EDITS = 3;
const MOVING_CHANCE = 0.5;

/** Whether a step changes only values or parts of sheets other than those in `taken`. */
function stays_away(step: Step, taken: ReadonlySet<number>): boolean {
  if (!PLAIN_EDITS.has(step.op) || !("sheet" in step) || taken.has(step.sheet)) return false;
  // A formula of the other person may point at the moved cells, and then has two right answers.
  return step.op !== "write" || step.cells.every((row) => row.every(is_plain_input));
}

function is_plain_input(input: CellInput): boolean {
  return typeof input !== "object" || input === null || !("f" in input);
}

/** Stands before the edit that is undone when a case with a second person is one list of steps. */
const MINE_NEXT: Step = { op: "undo" };

function peer_steps({ before, mine, theirs }: PeerCase): Step[] {
  return [...before, MINE_NEXT, mine, ...theirs];
}

/** The case a list of steps came from; undefined once the edit or everything after it is gone. */
function peer_case_of(steps: readonly Step[]): PeerCase | undefined {
  const at = steps.findIndex(({ op }) => op === MINE_NEXT.op);
  const [mine, ...theirs] = at < 0 ? [] : steps.slice(at + 1);
  if (!mine || theirs.length === 0) return undefined;
  return { before: steps.slice(0, at), mine, theirs };
}

/** A case whose undone edit moves cells, while the other person works on other sheets. */
function moving_peer_case(random: Random, edits: readonly Step[]): PeerCase | undefined {
  const cases = edits.flatMap((mine, at): PeerCase[] => {
    if (!MOVING_EDITS.has(mine.op) || !("sheet" in mine)) return [];
    const taken = new Set("toSheet" in mine ? [mine.sheet, mine.toSheet] : [mine.sheet]);
    const theirs = edits.slice(at + 1).filter((step) => stays_away(step, taken));
    if (theirs.length === 0) return [];
    return [{ before: edits.slice(0, at), mine, theirs: theirs.slice(0, PEER_EDITS) }];
  });

  return cases.length === 0 ? undefined : random.pick(cases);
}

/** A generated case cut into the document before, one plain edit, and what the other person does next. */
function peer_case(random: Random, steps: readonly Step[]): PeerCase | undefined {
  const edits = steps.filter(({ op }) => op !== "undo" && op !== "redo");
  if (options.parts && random.chance(MOVING_CHANCE)) return moving_peer_case(random, edits);
  const plain = edits.flatMap(({ op }, index) => (index > 2 && PLAIN_EDITS.has(op) ? [index] : []));
  if (plain.length === 0) return undefined;
  const at = random.pick(plain);
  const theirs = edits.slice(at + 1, at + 1 + random.between(1, PEER_EDITS));
  return { before: edits.slice(0, at), mine: edits[at] as Step, theirs };
}

/** Undoes and redoes one edit after another person's, next to a copy that only receives. */
function run_peer_case(id: string, { before, mine, theirs }: PeerCase): CaseResult {
  const result: CaseResult = { id, steps: [], faults: [] };
  const all = [...before, mine, ...theirs];
  const changing = changing_values(all);
  // Each document sorts by its own values, so random ones leave the rows in another order.
  if (changing && all.some(({ op }) => op === "sort")) {
    return unchecked_case(id, `sorted by changing ${changing}`);
  }
  if (changing) result.partly = changing;
  const unchanging = options.lines ? (["values", "saved", "view"] as const) : undefined;
  const aspects = changing ? (["saved"] as const) : unchanging;
  const [driver, copy, alone] = [new CoreDriver(core), new CoreDriver(core), new CoreDriver(core)];
  let state = driver.observe();

  const done = (answer: string | undefined) => {
    for (const operations of driver.sent.splice(0)) copy.receive(operations);
    state = driver.observe();
    const step = result.steps.length;
    result.steps.push({
      answer: answer ?? "",
      values: hash(state.values),
      saved: hash(state.saved),
    });

    if (step >= before.length) {
      result.faults.push(...state_faults(step, "copy", state, copy.observe(), aspects));
    }
  };

  /** Undoes or redoes this person's edit; false when core refuses. */
  const from_history = (op: "undo" | "redo"): boolean => {
    const answer = driver.apply({ op });
    done(answer);
    if (answer !== "applied") result.faults.push(refusal(result.steps.length - 1, op, answer));
    return answer === "applied";
  };

  try {
    for (const step of before) {
      done(driver.apply(step));
      alone.apply(step);
    }

    const applied = driver.apply(mine);
    done(applied);

    let same_answers = true;

    for (const step of theirs) {
      const answer = driver.applyRemote(step);
      done(answer);
      same_answers = alone.applyRemote(step) === answer && same_answers;
    }

    if (applied !== "applied") {
      result.partly = "undo: the edit was not applied";
    } else if (options.lines && !same_answers) {
      // Such as a merged cell that the first edit moved into the other person's way.
      result.partly = "undo: the other person's edit depends on the first one";
    } else if (from_history("undo")) {
      const undone = result.steps.length - 1;
      result.faults.push(...state_faults(undone, "undo", alone.observe(), state, aspects));
      // Where both wrote the same cells, whose content a redo shows is a choice, so builds are only compared.
      from_history("redo");
    }
  } catch (error) {
    const shown = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
    const place = { aspect: "", where: "", expected: "" };
    result.faults.push({ step: result.steps.length, check: "exception", ...place, shown });
    return result;
  }

  for (const document of [driver, copy, alone]) document.free();
  return result;
}

const first = Number(options.from);
const lines: string[] = [];
const counts = { faulty: 0, clean: 0, partly: 0, unchecked: 0 };
let steps_run = 0;

for (let index = first; index < first + Number(options.cases); index++) {
  const id = `edit.${index}`;
  const generated = editCase(seeds, new Random(Number(options.seed), id), id).steps;
  const steps = options.parts
    ? withParts(new Random(Number(options.seed), `parts.${id}`), generated)
    : generated;
  await core.start();
  let cut: PeerCase | undefined;
  if (options.lines) cut = lineCase(new Random(Number(options.seed), `lines.${id}`), steps);
  else if (options.peer) cut = peer_case(new Random(Number(options.seed), `peer.${id}`), steps);
  let result: CaseResult;

  if (!options.peer && !options.lines) result = run_case(id, steps);
  else if (cut) result = { ...run_peer_case(id, cut), peer: cut };
  else result = unchecked_case(id, "no plain edit to undo");

  if (options.shrink && result.faults.length > 0) {
    if (cut) {
      const steps_for = () => peer_steps(cut);
      result.examples = await shrunk(result.faults, steps_for, (candidate) => {
        const smaller = peer_case_of(candidate);
        return smaller ? run_peer_case(id, smaller) : unchecked_case(id, "nothing to undo");
      });
    } else {
      const steps_for = (fault: Fault) => steps.slice(0, fault.step + 1);
      result.examples = await shrunk(result.faults, steps_for, (candidate) =>
        run_case(id, candidate),
      );
    }
  }

  lines.push(JSON.stringify(result));
  steps_run += result.steps.length;

  if (result.faults.length > 0) counts.faulty += 1;
  else if (result.unchecked) counts.unchecked += 1;
  else if (result.partly) counts.partly += 1;
  else counts.clean += 1;
}

await mkdir(join(options.out, ".."), { recursive: true });
await Bun.write(options.out, `${lines.join("\n")}\n`);
console.log(
  `${lines.length} cases, ${steps_run} steps: ${counts.faulty} with a fault, ${counts.clean} checked and clean, ` +
    `${counts.partly} without a fault but only partly checked, ${counts.unchecked} not checked. See ${options.out}.`,
);
