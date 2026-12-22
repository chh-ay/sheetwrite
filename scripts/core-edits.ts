import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { loadCorpus } from "./conformance/corpus.js";
import { CoreDriver, type CoreState, loadCore } from "./engine-compare/core-driver.js";
import { editCase } from "./engine-compare/edits.js";
import { seedCalls } from "./engine-compare/formulas.js";
import { Random } from "./engine-compare/random.js";
import { differingLabels } from "./engine-compare/run-case.js";
import { shrinkCase } from "./engine-compare/shrink.js";
import type { Facts, Step, StepOp } from "./engine-compare/types.js";

/**
 * Runs generated edit sequences through core's own document, and checks it
 * against itself: undo must bring back the state before the edit, redo the one
 * after it, and a workbook opened from the save must show the same values.
 *
 *   bun scripts/core-edits.ts <core package> [--cases <n>] [--from <n>] [--out <file>] [--shrink] [--peer]
 *
 * The file has one line for each case, with a hash of the state after every
 * step, so two builds are compared by their files. With `--shrink` each kind
 * of fault in a case comes with the fewest steps that still show it.
 *
 * With `--peer` another person edits between an edit and its undo. The
 * document must then be the one in which only the other person edited, and a
 * copy that receives every operation must show the same after each step.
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
  },
});
const [folder] = positionals;
if (folder === undefined) throw new Error("usage: bun scripts/core-edits.ts <core package>");

const VOLATILE = /\b(?:RAND(?:BETWEEN|ARRAY)?|NOW|TODAY)\(/i;
const PLACES_KEPT = 4;

interface Fault {
  step: number;
  check: "undo" | "redo" | "reload" | "copy" | "exception";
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
  /** The fewest steps that show each kind of fault, and what they show. */
  examples?: { steps: Step[]; fault: Fault }[];
  /** The edits of a case with a second person. */
  peer?: PeerCase;
}

const core = await loadCore(folder);
const seeds = seedCalls((await loadCorpus()).cases);
const hash = (facts: Facts) => Bun.hash(JSON.stringify(facts)).toString(36);

/** Where the shown state is not the expected one. */
function state_faults(
  step: number,
  check: Fault["check"],
  expected: CoreState,
  shown: CoreState,
): Fault[] {
  return (["values", "saved"] as const).flatMap((aspect) =>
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

/**
 * Runs one case. Random numbers, the clock and iterated circular formulas
 * change with every calculation, so a case with one of them isn't checked.
 */
function run_case(id: string, steps: readonly Step[]): CaseResult {
  const result: CaseResult = { id, steps: [], faults: [] };
  const iterates = steps.some((step) => step.op === "iterate" && step.enabled);
  const checked = !iterates && !VOLATILE.test(JSON.stringify(steps));
  const undone: { before: CoreState; after: CoreState }[] = [];
  const done: { before: CoreState; after: CoreState }[] = [];
  const driver = new CoreDriver(core);
  let state = driver.observe();

  const compare = (step: number, check: Fault["check"], expected: CoreState, shown: CoreState) => {
    if (checked) result.faults.push(...state_faults(step, check, expected, shown));
  };

  for (const [index, step] of steps.entries()) {
    const could_undo = driver.canUndo;
    const could_redo = driver.canRedo;
    let answer: string | undefined;

    try {
      answer = driver.apply(step);
      const before = state;
      state = driver.observe();

      const from_history = (step.op === "undo" && could_undo) || (step.op === "redo" && could_redo);

      if (from_history && answer !== "applied") {
        // Core keeps a refused step, so the next undo or redo meets it again. Only one that is too
        // large is given up, sometimes with the steps before it, which ends what can be checked.
        compare(index, step.op as "undo" | "redo", before, state);
        if (answer === "resource-limit") {
          result.steps.push({ answer: `${step.op} given up`, values: "", saved: "" });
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

async function shrunk(id: string, steps: readonly Step[], faults: readonly Fault[]) {
  const examples: { steps: Step[]; fault: Fault }[] = [];
  const seen = new Set<string>();

  for (const fault of faults) {
    const kind = fault_kind(fault);
    if (seen.has(kind)) continue;
    seen.add(kind);

    const found = async (candidate: Step[]) => {
      await core.start();
      return run_case(id, candidate).faults.find((other) => fault_kind(other) === kind);
    };

    const start = steps.slice(0, fault.step + 1);
    const small = await shrinkCase(start, async (candidate) => Boolean(await found(candidate)));
    examples.push({ steps: small, fault: (await found(small)) ?? fault });
  }

  return examples;
}

/** Edits whose undo leaves no question of whose rows are whose. */
const PLAIN_EDITS: ReadonlySet<StepOp> = new Set(["write", "clear"]);
const PEER_EDITS = 3;

interface PeerCase {
  before: Step[];
  mine: Step;
  theirs: Step[];
}

/** A generated case cut into the document before, one plain edit, and what the other person does next. */
function peer_case(random: Random, steps: readonly Step[]): PeerCase | undefined {
  const edits = steps.filter(({ op }) => op !== "undo" && op !== "redo");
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
  if (VOLATILE.test(JSON.stringify(all)) || all.some(({ op }) => op === "iterate")) return result;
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
      result.faults.push(...state_faults(step, "copy", state, copy.observe()));
    }
  };

  try {
    for (const step of before) {
      done(driver.apply(step));
      alone.apply(step);
    }

    const applied = driver.apply(mine);
    done(applied);

    for (const step of theirs) {
      done(driver.applyRemote(step));
      alone.applyRemote(step);
    }

    if (applied !== "applied") return result;
    done(driver.apply({ op: "undo" }));
    result.faults.push(...state_faults(result.steps.length - 1, "undo", alone.observe(), state));
    // Where both wrote the same cells, whose content a redo shows is a choice, so builds are only compared.
    done(driver.apply({ op: "redo" }));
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
let faulty = 0;
let steps_run = 0;

for (let index = first; index < first + Number(options.cases); index++) {
  const id = `edit.${index}`;
  const { steps } = editCase(seeds, new Random(Number(options.seed), id), id);
  await core.start();
  const cut = options.peer
    ? peer_case(new Random(Number(options.seed), `peer.${id}`), steps)
    : undefined;
  if (options.peer && cut === undefined) continue;
  const result = cut ? run_peer_case(id, cut) : run_case(id, steps);
  if (cut) result.peer = cut;

  if (options.shrink && !cut && result.faults.length > 0) {
    result.examples = await shrunk(id, steps, result.faults);
  }

  lines.push(JSON.stringify(result));
  steps_run += result.steps.length;
  if (result.faults.length > 0) faulty += 1;
}

await mkdir(join(options.out, ".."), { recursive: true });
await Bun.write(options.out, `${lines.join("\n")}\n`);
console.log(
  `${lines.length} cases, ${steps_run} steps, ${faulty} cases with a fault. See ${options.out}.`,
);
