import type { CompareResult } from "./compare.js";
import { type FindingGroup, isKnownBefore } from "./findings.js";
import { cellName, inputFact } from "./observe.js";
import { CHECKS, type CheckName, type Step } from "./types.js";

const CASES_SHOWN = 3;
const STEP_TEXT_LIMIT = 400;
const LISTED = 60;

/** Whether a build may replace the older one: everything it changes is approved, and it adds no fault. */
export function isClean({ groups, notExamined: not_examined }: CompareResult): boolean {
  return (
    not_examined.every(({ symptom }) => isKnownBefore(symptom)) &&
    groups.every(({ symptom, approval }) => approval !== undefined || isKnownBefore(symptom))
  );
}

function step_text(step: Step): string {
  if (step.op === "write") {
    const cells = step.cells.flatMap((inputs, row) =>
      inputs.flatMap((input, col) =>
        input === null && step.cells.length * inputs.length > 1
          ? []
          : [`${cellName(step.row + row, step.col + col)} ${inputFact(input) || "empty"}`],
      ),
    );

    return `write sheet ${step.sheet} (${step.how}): ${cells.join("; ")}`;
  }

  const { op, ...fields } = step;
  return Object.keys(fields).length === 0 ? op : `${op} ${JSON.stringify(fields)}`;
}

function shortened(text: string): string {
  return text.length <= STEP_TEXT_LIMIT ? text : `${text.slice(0, STEP_TEXT_LIMIT)}…`;
}

function group_text(group: FindingGroup, index: number): string {
  const { symptom, example, cases, count, functions, approval } = group;
  const { kind, what, change, sides, where, before, after } = symptom;
  const title =
    kind === "inconsistency"
      ? `${CHECKS[what as CheckName]}: fails in ${sides.join(" and ")} (${change})`
      : kind === "failure"
        ? `${what} in ${sides.join(" and ")}: ${change}`
        : `${what}: ${change}`;
  const [left, right] = kind === "difference" ? ["before", "after"] : ["expected", "shown"];

  return [
    `### ${index + 1}. ${title}`,
    "",
    `${count} found${functions.length > 0 ? `, with ${functions.join(", ")}` : ""}. Cases: ${cases.slice(0, CASES_SHOWN).join(", ")}${approval ? `. Approved: ${approval}` : ""}`,
    "",
    ...example.map((step) => `- \`${shortened(step_text(step))}\``),
    "",
    ...(where === "" ? [] : [`At \`${where}\`:`]),
    ...(before === "" ? [] : [`- ${left}: \`${shortened(before)}\``]),
    ...(after === "" ? [] : [`- ${right}: \`${shortened(after)}\``]),
    "",
  ].join("\n");
}

function listed(items: readonly string[]): string {
  if (items.length === 0) return "none";
  const more = items.length > LISTED ? `, and ${items.length - LISTED} more` : "";
  return items.slice(0, LISTED).join(", ") + more;
}

function section(title: string, groups: readonly FindingGroup[]): string {
  return [`## ${title}: ${groups.length}`, "", ...groups.map(group_text)].join("\n");
}

function coverage_text({ coverage }: CompareResult): string {
  const { functions } = coverage;
  const missing = Object.entries(functions).filter(([, use]) => use.shapes.length < 8);

  return [
    "## Coverage",
    "",
    `- Functions called: ${Object.keys(functions).length}; never called: ${listed(coverage.functionsNeverCalled)}`,
    `- Functions seen with fewer than 8 kinds of argument: ${listed(missing.map(([name, use]) => `${name} (${use.shapes.length})`))}`,
    `- Kinds of argument: ${Object.entries(coverage.shapes)
      .map(([shape, count]) => `${shape} ${count}`)
      .join(", ")}`,
    `- Pairs of functions with one inside the other: ${coverage.nestedPairs}`,
    `- Formulas entered: ${coverage.formulas}; ${coverage.formulasNotRead} are not in the counts above, because their text has no complete structure`,
    `- Steps: ${Object.entries(coverage.steps)
      .map(([op, count]) => `${op} ${count}`)
      .join(", ")}`,
    `- Steps never taken: ${listed(coverage.stepsNeverTaken)}`,
    `- Exported functions never called: ${listed(coverage.methodsNeverCalled)}`,
    "",
  ].join("\n");
}

/** The result as Markdown, the findings that need a decision first. */
export function reportText(result: CompareResult): string {
  const { groups, surfaces, excel, notExamined: not_examined } = result;
  const { before, after } = surfaces;
  const of = (kind: string) => groups.filter(({ symptom }) => symptom.kind === kind);
  const differences = of("difference");
  const only = (left: readonly string[], right: readonly string[]) =>
    listed(left.filter((name) => !right.includes(name)));
  return [
    "# Engine comparison",
    "",
    `${isClean(result) ? "Clean" : "Not clean"}: ${result.cases} cases, ${result.steps} steps compared, ${result.stepsNotCompared} not compared after an earlier difference, crash or hang.`,
    "",
    `- Engines: ${result.engines.before} before, ${result.engines.after} after`,
    `- Reads of a sheet too large to compare every cell: ${result.partlyRead}`,
    `- Exports only in the older build: ${only(before.exports, after.exports)}; only in the newer: ${only(after.exports, before.exports)}`,
    `- Formula functions only in the older build: ${only(before.formulas, after.formulas)}; only in the newer: ${only(after.formulas, before.formulas)}`,
    `- Recorded Excel results: ${excel.checks}; the older build gives ${excel.agree.before} of them, the newer ${excel.agree.after}`,
    ...excel.changed.map(
      (change) =>
        `  - \`${change.formula}\` is \`${change.excel}\` in Excel, \`${change.before}\` before, \`${change.after}\` after`,
    ),
    `- Approved differences that matched nothing: ${listed(result.unusedApprovals)}`,
    "",
    ...not_examined.map(({ key, count }) => `- Not examined: ${count} more of ${key}`),
    "",
    section(
      "Differences",
      differences.filter(({ approval }) => !approval),
    ),
    section("Crashes and hangs", of("failure")),
    section("Inconsistencies within one build", of("inconsistency")),
    section(
      "Approved differences",
      differences.filter(({ approval }) => approval),
    ),
    coverage_text(result),
  ].join("\n");
}
