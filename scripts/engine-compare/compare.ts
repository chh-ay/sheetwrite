import { type Approval, approvalFor } from "./approvals.js";
import { Coverage, type CoverageSummary } from "./coverage.js";
import { EngineProcess } from "./engine-process.js";
import {
  caseFormulas,
  differences,
  differingSteps,
  failures,
  type Finding,
  type FindingGroup,
  groupFindings,
  inconsistencies,
  type Runs,
  type Side,
  SIDES,
  type Symptom,
  symptomKey,
} from "./findings.js";
import { cellName } from "./observe.js";
import type { Plan } from "./plan.js";
import { shrinkCase } from "./shrink.js";
import {
  CHECKS,
  type CheckName,
  type EngineCase,
  type ExcelResult,
  type Step,
  type Surface,
} from "./types.js";

export interface CompareSettings {
  directories: Record<Side, string>;
  /** The fingerprint of each engine, for the report. */
  engines: Record<Side, string>;
  jobs: number;
  timeoutMs: number;
  /** Findings of one symptom made small; the rest only count, unless the first are all approved. */
  examined: number;
  approvals: readonly Approval[];
  /** Leaves out what both builds show alike, so a run judges the change and nothing else. */
  changesOnly: boolean;
  progress: (line: string) => void;
}

/** How the recorded Excel results compare with each build, over the checks that have one. */
interface ExcelTally {
  checks: number;
  agree: Record<Side, number>;
  /** The checks where only one build agrees with Excel. */
  changed: { caseId: string; formula: string; excel: string; before: string; after: string }[];
}

/** Findings of one symptom and subject that were counted and not made small. */
export interface NotExamined {
  key: string;
  symptom: Pick<Symptom, "kind" | "sides">;
  count: number;
}

export interface CompareResult {
  engines: Record<Side, string>;
  cases: number;
  steps: number;
  surfaces: Record<Side, Surface>;
  groups: FindingGroup[];
  /** Steps nobody compared, because the case had differed, crashed or hung before them. */
  stepsNotCompared: number;
  /** Reads of a sheet too large to compare every cell. */
  partlyRead: number;
  notExamined: NotExamined[];
  excel: ExcelTally;
  coverage: CoverageSummary;
  unusedApprovals: string[];
}

const PROGRESS_MS = 15_000;
const HANG_SHRINK_TIMEOUT_MS = 2_000;

interface RunWishes {
  /** The steps to get the full observations of. */
  details?: number[];
  /** The checks of a build against itself; left out, all of them. */
  checks?: CheckName[];
  /** Runs this build only, and gives its run for both. */
  only?: Side;
  timeoutMs?: number;
}

const ALL_CHECKS = Object.keys(CHECKS) as CheckName[];

/** The two builds, each in a process of its own. */
class BuildPair {
  private readonly builds: Record<Side, EngineProcess>;
  window = true;

  constructor({ directories, timeoutMs }: CompareSettings) {
    this.builds = {
      before: new EngineProcess(directories.before, timeoutMs),
      after: new EngineProcess(directories.after, timeoutMs),
    };
  }

  async start(): Promise<Record<Side, Surface>> {
    const [before, after] = await Promise.all([
      this.builds.before.start(),
      this.builds.after.start(),
    ]);
    // Both sides are read the same way, or a reader's limits would look like a difference.
    this.window = before.window && after.window;
    return { before, after };
  }

  async run(steps: Step[], wishes: RunWishes = {}): Promise<Runs> {
    const { details = [], checks = ALL_CHECKS, only, timeoutMs: timeout_ms } = wishes;
    const request = { steps, details, checks, window: this.window };

    if (only) {
      const run = await this.builds[only].run(request, timeout_ms);
      return { before: run, after: run };
    }

    const [before, after] = await Promise.all([
      this.builds.before.run(request, timeout_ms),
      this.builds.after.run(request, timeout_ms),
    ]);
    return { before, after };
  }

  get hangsOften(): boolean {
    return SIDES.some((side) => this.builds[side].hangsOften);
  }

  stop(): void {
    for (const side of SIDES) this.builds[side].stop();
  }
}

class Comparison {
  private readonly pairs: BuildPair[];
  private readonly coverage = new Coverage();
  private readonly excel: ExcelTally = {
    checks: 0,
    agree: { before: 0, after: 0 },
    changed: [],
  };

  private steps = 0;
  private steps_not_compared = 0;
  private partly_read = 0;

  constructor(
    private readonly plan: Plan,
    private readonly settings: CompareSettings,
  ) {
    this.pairs = Array.from({ length: settings.jobs }, () => new BuildPair(settings));
  }

  async run(): Promise<CompareResult> {
    const started = await Promise.all(this.pairs.map((pair) => pair.start()));
    const [surfaces] = started;
    if (!surfaces) throw new Error("a comparison needs at least one job");

    try {
      const { makers } = this.plan;
      const found = await this.each("cases", makers, (pair, maker) =>
        this.scan(pair, maker.make()),
      );

      const { groups, not_examined } = await this.examine(found.flat());
      return {
        engines: this.settings.engines,
        cases: makers.length,
        steps: this.steps,
        stepsNotCompared: this.steps_not_compared,
        partlyRead: this.partly_read,
        surfaces,
        groups,
        notExamined: not_examined,
        excel: this.sorted_excel(),
        coverage: this.coverage.summary(this.plan.functions, surfaces.after.exports),
        unusedApprovals: this.settings.approvals
          .filter(({ id }) => !groups.some(({ approval }) => approval === id))
          .map(({ id }) => id),
      };
    } finally {
      for (const pair of this.pairs) pair.stop();
    }
  }

  /** Runs `work` on every item, with each pair of builds taking the next one, in item order. */
  private async each<Item, Result>(
    label: string,
    items: readonly Item[],
    work: (pair: BuildPair, item: Item) => Promise<Result>,
  ): Promise<Result[]> {
    const results: Result[] = [];
    const start = Date.now();
    let next = 0;
    let reported = start;
    await Promise.all(
      this.pairs.map(async (pair) => {
        for (let index = next++; index < items.length; index = next++) {
          results[index] = await work(pair, items[index] as Item);
          if (Date.now() - reported < PROGRESS_MS) continue;
          reported = Date.now();
          const seconds = Math.round((reported - start) / 1000);
          this.settings.progress(`${label}: ${index} of ${items.length}, ${seconds} s`);
        }
      }),
    );

    return results;
  }

  private async scan(pair: BuildPair, made: EngineCase): Promise<Finding[]> {
    const { steps, excel } = made;
    const runs = await pair.run(steps, { details: excel ? [excel.step] : [] });
    for (const side of SIDES) this.check_driver_fits(side, runs[side]);
    if (excel) this.tally_excel(made, excel, runs);
    for (const side of SIDES) this.coverage.addCalled(runs[side].called);
    this.partly_read += runs.after.partlyRead;
    const ran = steps_run(runs);
    this.coverage.addSteps(steps.slice(0, ran));

    const [differs = ran] = made.setup === undefined ? differingSteps(runs) : [];
    const compared = Math.min(ran, differs + 1);
    this.steps += compared;
    this.steps_not_compared += ran - compared;

    const shown = await this.symptoms(pair, made, runs);
    const found = this.settings.changesOnly
      ? shown.filter(({ kind, sides }) => kind === "difference" || sides.length < SIDES.length)
      : shown;
    const findings = found.map((symptom) => ({
      caseId: made.id,
      family: made.family,
      steps: steps_showing(made, symptom),
      history: steps.slice(0, symptom.step < 0 ? steps.length : symptom.step + 1),
      symptom,
    }));

    return [...findings, ...(await this.scan_after_failure(pair, made, runs))];
  }

  /** Ends the run when the driver calls something a build doesn't export: its cases compare nothing. */
  private check_driver_fits(side: Side, { failure }: Runs[Side]): void {
    if (failure === undefined || !/is not a (?:function|constructor)/.test(failure.message)) return;
    const { directories } = this.settings;
    throw new Error(`driver.ts does not fit ${directories[side]}: ${failure.message}`);
  }

  private async symptoms(pair: BuildPair, made: EngineCase, runs: Runs): Promise<Symptom[]> {
    const differing = differingSteps(runs);
    // After the first difference the workbooks are no longer the same.
    const steps = made.setup === undefined ? differing.slice(0, 1) : differing;
    const detailed =
      steps.length === 0 ? runs : await pair.run(made.steps, { details: steps, checks: [] });
    return [...differences(detailed, steps), ...failures(runs), ...inconsistencies(runs)];
  }

  /** What the steps show that a trap or a hang kept from running, when they stand alone. */
  private async scan_after_failure(
    pair: BuildPair,
    made: EngineCase,
    runs: Runs,
  ): Promise<Finding[]> {
    const { setup, steps } = made;
    const failed = SIDES.flatMap((side) => runs[side].failure ?? []);
    if (failed.length === 0) return [];

    if (setup === undefined || pair.hangsOften) {
      this.steps_not_compared += Math.max(0, steps.length - steps_run(runs) - 1);
      return [];
    }

    const lone = steps.slice(setup);
    const known = Math.min(...failed.map(({ step }) => step));
    let parts: Step[][];
    if (known >= setup) parts = [steps.slice(known + 1)];
    else if (lone.length > 1) {
      const middle = Math.ceil(lone.length / 2);
      parts = [lone.slice(0, middle), lone.slice(middle)];
    } else return [];
    const findings: Finding[] = [];

    for (const part of parts) {
      if (part.length === 0) continue;
      const rest = { ...made, steps: [...steps.slice(0, setup), ...part] };
      findings.push(...(await this.scan(pair, rest)));
    }

    return findings;
  }

  private tally_excel(made: EngineCase, excel: ExcelResult, runs: Runs): void {
    const label = `${excel.sheet}!${cellName(excel.row, excel.col)}`;
    const [before, after] = SIDES.map(
      (side) => runs[side].details[excel.step]?.values[label] ?? "",
    ) as [string, string];
    const agrees = { before: before === excel.value, after: after === excel.value };
    this.excel.checks += 1;
    for (const side of SIDES) if (agrees[side]) this.excel.agree[side] += 1;
    if (agrees.before === agrees.after) return;
    const [formula = ""] = caseFormulas(made.steps.slice(excel.step, excel.step + 1));
    this.excel.changed.push({ caseId: made.id, formula, excel: excel.value, before, after });
  }

  private sorted_excel(): ExcelTally {
    this.excel.changed.sort((a, b) => a.caseId.localeCompare(b.caseId));
    return this.excel;
  }

  /**
   * Makes findings small and groups them. Of each symptom the first few are
   * enough to show a problem, but an approved one could hide others that
   * look like it, so all of its findings are examined.
   */
  private async examine(
    findings: Finding[],
  ): Promise<{ groups: FindingGroup[]; not_examined: NotExamined[] }> {
    const { examined, approvals } = this.settings;
    const approved = (group: FindingGroup) => approvalFor(group, approvals)?.id;
    const waiting = new Map<string, Finding[]>();

    for (const finding of findings) {
      const key = coarse_key(finding);
      waiting.set(key, [...(waiting.get(key) ?? []), finding]);
    }

    const small = new Map<string, Finding[]>();
    for (let batch = [...waiting]; batch.length > 0;) {
      const items = batch.flatMap(([key, list]) =>
        list
          .splice(0, small.has(key) ? list.length : examined)
          .map((finding) => ({ key, finding })),
      );

      const shrunk = await this.each("findings", items, (pair, { finding }) =>
        this.shrink(pair, finding),
      );

      for (const [index, { key }] of items.entries()) {
        small.set(key, [...(small.get(key) ?? []), shrunk[index] as Finding]);
      }

      batch = batch.filter(
        ([key, list]) =>
          list.length > 0 &&
          groupFindings(small.get(key) ?? [], approved).every(({ approval }) => approval),
      );
    }

    const groups = groupFindings([...small.values()].flat(), approved);
    const not_examined = [...waiting].flatMap(([key, [first, ...more]]) =>
      first ? [{ key, symptom: first.symptom, count: more.length + 1 }] : [],
    );

    return { groups, not_examined };
  }

  private async shrink(pair: BuildPair, finding: Finding): Promise<Finding> {
    const { kind, what, sides } = finding.symptom;
    const wanted = symptomKey(finding.symptom);
    const wishes: RunWishes = {
      checks: kind === "inconsistency" ? [what as CheckName] : kind === "failure" ? ALL_CHECKS : [],
      // What one build shows alone must stay its own while the case gets smaller, so both run.
      ...(kind !== "difference" && sides.length === SIDES.length ? { only: "after" as const } : {}),
      ...(what === "hang" ? { timeoutMs: HANG_SHRINK_TIMEOUT_MS } : {}),
    };

    const shown = async (steps: Step[], more: RunWishes = {}): Promise<Symptom | undefined> => {
      const details = kind === "difference" ? steps.map((_, step) => step) : [];
      const runs = await pair.run(steps, { ...wishes, details, ...more });

      return [
        ...differences(runs, differingSteps(runs)),
        ...failures(runs),
        ...inconsistencies(runs),
      ].find((candidate) => symptomKey(candidate) === wanted);
    };

    for (const steps of [finding.steps, finding.history]) {
      if (!(await shown(steps))) continue;
      const small = await shrinkCase(steps, async (smaller) => Boolean(await shown(smaller)));
      const symptom = (await shown(small, { only: undefined })) ?? finding.symptom;
      return { ...finding, steps: small, symptom };
    }

    const change = `${finding.symptom.change}, not every time`;
    return { ...finding, symptom: { ...finding.symptom, change } };
  }
}

/** The steps both builds got through. */
function steps_run(runs: Runs): number {
  return Math.min(...SIDES.map((side) => runs[side].hashes.length));
}

/** The steps of a case that show `symptom`: up to its step, or its own step where steps stand alone. */
function steps_showing({ steps, setup }: EngineCase, { step }: Symptom): Step[] {
  if (step < 0 || step >= steps.length) return steps;
  const own = steps[step];
  return setup === undefined || step < setup || !own
    ? steps.slice(0, step + 1)
    : [...steps.slice(0, setup), own];
}

/** What findings have in common before they are small: the symptom, and the function under test. */
function coarse_key({ caseId: case_id, family, symptom }: Finding): string {
  const subject = family === "function" ? case_id.split(".").slice(0, 2).join(".") : family;
  return `${symptomKey(symptom)} | ${subject}`;
}

/** Runs every case of `plan` on both builds and explains what differs. */
export function compareBuilds(plan: Plan, settings: CompareSettings): Promise<CompareResult> {
  return new Comparison(plan, settings).run();
}
