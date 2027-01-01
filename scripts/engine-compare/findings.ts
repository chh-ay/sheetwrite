import { parseFormula } from "./formula-tree.js";
import { calledFunctions } from "./formulas.js";
import { differingLabels } from "./run-case.js";
import {
  ASPECTS,
  type CaseFamily,
  type CaseRun,
  type Observation,
  type Step,
  type StepOp,
} from "./types.js";

export type Side = "before" | "after";
export const SIDES: readonly Side[] = ["before", "after"];
export type Runs = Record<Side, CaseRun>;

/**
 * One thing a case shows: the builds differ, a build stops or hangs, or a
 * build contradicts itself.
 */
export interface Symptom {
  kind: "difference" | "failure" | "inconsistency";
  /** What differs, how a run ended, or which check failed. */
  what: string;
  /** How: `text → #VALUE!`, or the message of a failure. */
  change: string;
  /** The builds that show it; a difference always needs both. */
  sides: Side[];
  step: number;
  where: string;
  before: string;
  after: string;
}

export interface Finding {
  caseId: string;
  family: CaseFamily;
  /** The steps expected to show the symptom. */
  steps: Step[];
  /** Everything the case did up to the symptom, for one that needs more than `steps`. */
  history: Step[];
  symptom: Symptom;
}

export interface FindingGroup {
  key: string;
  symptom: Symptom;
  functions: string[];
  edits: StepOp[];
  /** The smallest case found that shows it. */
  example: Step[];
  cases: string[];
  count: number;
  approval?: string;
}

const LAST_DIGITS = 1e-11;
/** Steps every case has, which say nothing about the cause. */
const SETUP: ReadonlySet<StepOp> = new Set(["sheet", "write", "text"]);

/** What a symptom looks like and which builds show it: one build's own fault is never another's. */
export function symptomKey({ kind, what, change, sides }: Symptom): string {
  return [kind, what, change, sides.join("+")].join(" | ");
}

/** Whether the older build has it too, so that the newer one adds nothing. */
export function isKnownBefore({ kind, sides }: Pick<Symptom, "kind" | "sides">): boolean {
  return kind !== "difference" && sides.includes("before");
}

/** What kind of value a fact is, with an error's own name. */
function fact_kind(fact: string | undefined): string {
  if (fact === undefined) return "nothing";
  if (fact.startsWith("#")) return fact;
  if (fact.startsWith('"')) return "text";
  if (fact.startsWith("=")) return "formula";
  if (fact === "TRUE" || fact === "FALSE") return "logical";
  return fact !== "" && Number.isFinite(Number(fact)) ? "number" : "other";
}

function change_of(before: string | undefined, after: string | undefined): string {
  const kinds = [fact_kind(before), fact_kind(after)];
  if (kinds[0] !== "number" || kinds[1] !== "number") return kinds.join(" → ");
  const [left, right] = [Number(before), Number(after)];
  const close = Math.abs(left - right) <= LAST_DIGITS * Math.max(Math.abs(left), Math.abs(right));
  return close ? "number, last digits" : "number → another number";
}

/** The first place of each kind of change in each aspect, so one difference never hides another. */
function differences_at(step: number, before: Observation, after: Observation): Symptom[] {
  const symptoms = ASPECTS.flatMap((aspect) =>
    differingLabels(before[aspect], after[aspect]).map((where): Symptom => {
      const [left, right] = [before[aspect][where], after[aspect][where]];

      return {
        kind: "difference",
        what: aspect,
        change: aspect === "values" || aspect === "saved" ? change_of(left, right) : "differs",
        sides: ["before", "after"],
        step,
        where,
        before: left ?? "nothing",
        after: right ?? "nothing",
      };
    }),
  );

  return first_of_each(symptoms);
}

function first_of_each(symptoms: readonly Symptom[]): Symptom[] {
  const first = new Map<string, Symptom>();

  for (const symptom of symptoms) {
    const key = symptomKey(symptom);
    if (!first.has(key)) first.set(key, symptom);
  }

  return [...first.values()];
}

/** The steps at which the builds' observations differ, by their hashes. */
export function differingSteps({ before, after }: Runs): number[] {
  const count = Math.min(before.hashes.length, after.hashes.length);
  return Array.from({ length: count }, (_, step) => step).filter((step) => {
    const other = after.hashes[step];
    return before.hashes[step]?.some((hash, aspect) => hash !== other?.[aspect]);
  });
}

/** The differences at the steps both runs hold in full. */
export function differences(runs: Runs, steps: readonly number[]): Symptom[] {
  return steps.flatMap((step) => {
    const before = runs.before.details[step];
    const after = runs.after.details[step];
    return before && after ? differences_at(step, before, after) : [];
  });
}

/** Marks what both builds show at the same step and place, with the same values, as shared. */
function with_sides(symptoms: Record<Side, readonly Symptom[]>): Symptom[] {
  const place = ({ kind, what, change, step, where, before, after }: Symptom) =>
    JSON.stringify([kind, what, change, step, where, before, after]);
  const places = {
    before: new Set(symptoms.before.map(place)),
    after: new Set(symptoms.after.map(place)),
  };

  const sided = SIDES.flatMap((side) =>
    symptoms[side].map((symptom) => ({
      ...symptom,
      sides: SIDES.filter((other) => places[other].has(place(symptom))),
    })),
  );

  return first_of_each(sided);
}

export function failures(runs: Runs): Symptom[] {
  const failure_in = (side: Side): Symptom[] => {
    const { failure } = runs[side];
    if (!failure) return [];

    return [
      {
        kind: "failure",
        what: failure.kind,
        change: failure.message.replaceAll(/\d+/g, "n"),
        sides: [side],
        step: failure.step,
        where: "",
        before: "",
        after: failure.message,
      },
    ];
  };

  return with_sides({ before: failure_in("before"), after: failure_in("after") });
}

/** The checks of a build against itself that failed; `before` is the expected fact. */
export function inconsistencies(runs: Runs): Symptom[] {
  const failed_in = (side: Side): Symptom[] =>
    runs[side].inconsistencies.map(({ step, check, where, expected, actual }) => ({
      kind: "inconsistency",
      what: check,
      change: check === "report" ? "not reported" : change_of(expected, actual),
      sides: [side],
      step,
      where,
      before: expected,
      after: actual,
    }));

  return with_sides({ before: failed_in("before"), after: failed_in("after") });
}

/** Every formula a case enters, in a cell or a name. */
export function caseFormulas(steps: readonly Step[]): string[] {
  return steps.flatMap((step) => {
    if (step.op === "text") return step.formulas;
    if (step.op === "preview" || step.op === "fill") return [step.formula];
    if (step.op === "rules")
      return step.rules.flatMap(({ condition }) =>
        "formula" in condition ? [condition.formula] : [],
      );
    if (step.op === "name") return "formula" in step.target ? [step.target.formula] : [];
    if (step.op !== "write") return [];
    return step.cells
      .flat()
      .flatMap((input) =>
        typeof input === "object" && input !== null && "f" in input ? [input.f] : [],
      );
  });
}

function case_functions(steps: readonly Step[]): string[] {
  const names = caseFormulas(steps).flatMap((formula) => {
    const tree = parseFormula(formula);
    return tree ? calledFunctions(tree) : [];
  });

  return [...new Set(names)].sort();
}

/**
 * Findings whose smallest cases use the same functions and edits, with the
 * same symptom. `approved` names the approval of a group, before groups merge:
 * an approved one never takes in another that nobody approved.
 */
export function groupFindings(
  findings: readonly Finding[],
  approved: (group: FindingGroup) => string | undefined,
): FindingGroup[] {
  const groups = new Map<string, FindingGroup>();
  for (const { caseId: case_id, steps, symptom } of findings) {
    const functions = case_functions(steps);
    const edits = [...new Set(steps.map(({ op }) => op))].filter((op) => !SETUP.has(op)).sort();
    const key = [symptomKey(symptom), functions.join(","), edits.join(",")].join(" | ");
    const group = groups.get(key);

    if (!group) {
      groups.set(key, {
        key,
        symptom,
        functions,
        edits,
        example: steps,
        cases: [case_id],
        count: 1,
      });

      continue;
    }

    group.count += 1;
    group.cases.push(case_id);

    if (JSON.stringify(steps).length < JSON.stringify(group.example).length) {
      group.example = steps;
      group.symptom = symptom;
    }
  }

  for (const group of groups.values()) {
    const approval = approved(group);
    if (approval !== undefined) group.approval = approval;
  }

  return merge_supersets([...groups.values()]);
}

/**
 * Puts a group into the one with the same symptom that needs fewer functions
 * and edits: `SUM(DATEVALUE(…))` shows what `DATEVALUE(…)` shows.
 */
function merge_supersets(groups: FindingGroup[]): FindingGroup[] {
  const size = (group: FindingGroup) => group.functions.length + group.edits.length;
  const kept: FindingGroup[] = [];

  for (const group of groups.sort((a, b) => size(a) - size(b))) {
    const smaller = kept.find(
      (other) =>
        size(other) > 0 &&
        symptomKey(other.symptom) === symptomKey(group.symptom) &&
        other.approval === group.approval &&
        other.functions.every((name) => group.functions.includes(name)) &&
        other.edits.every((op) => group.edits.includes(op)),
    );

    if (!smaller) kept.push(group);
    else {
      smaller.count += group.count;
      smaller.cases.push(...group.cases);
    }
  }

  return kept.sort((a, b) => b.count - a.count);
}
