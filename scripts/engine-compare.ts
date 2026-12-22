import { mkdir } from "node:fs/promises";
import { availableParallelism } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { readApprovals } from "./engine-compare/approvals.js";
import { compareBuilds } from "./engine-compare/compare.js";
import { planRun, RUN_SIZES } from "./engine-compare/plan.js";
import { isClean, reportText } from "./engine-compare/report.js";

/**
 * Runs two builds of the engine on the same workbooks, formulas and edits and
 * reports every difference between them.
 *
 *   bun scripts/engine-compare.ts <before> <after> [options]
 *
 * `before` and `after` are `packages/wasm` folders with a built `pkg`: of
 * another checkout, or of a release unpacked from npm. Give one folder twice
 * to check a build against itself.
 *
 *   --run short|long     how many cases (default short)
 *   --seed <n>           the same seed gives the same cases (default 1)
 *   --only <pattern>     only the cases whose id matches, such as `^edit\\.`
 *   --jobs <n>           pairs of processes (default half the CPU threads)
 *   --timeout <seconds>  a case that takes longer hangs (default 20)
 *   --examine <n>        findings of one symptom to make small (default 4)
 *   --approved <file>    the approved differences
 *   --out <folder>       where report.md and report.json go
 *
 * Exits 1 when the newer build shows a difference that is not approved, or a
 * crash, hang or inconsistency that the older one does not have.
 */
const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    run: { type: "string", default: "short" },
    seed: { type: "string", default: "1" },
    only: { type: "string" },
    jobs: { type: "string" },
    timeout: { type: "string", default: "20" },
    examine: { type: "string", default: "4" },
    approved: {
      type: "string",
      default: fileURLToPath(new URL("engine-compare/approved.json", import.meta.url)),
    },
    out: { type: "string", default: "test-results/engine-compare" },
  },
});

function whole_number(name: string, text: string): number {
  const number = Number(text);
  if (!Number.isSafeInteger(number) || number < 1) throw new Error(`--${name} takes a whole number`);
  return number;
}

const [before, after] = positionals;
if (before === undefined || after === undefined || positionals.length > 2) {
  throw new Error("usage: bun scripts/engine-compare.ts <before> <after> [options]");
}
if (options.run !== "short" && options.run !== "long") throw new Error("--run is short or long");

const plan = await planRun(whole_number("seed", options.seed), RUN_SIZES[options.run]);
if (options.only !== undefined) {
  const pattern = new RegExp(options.only);
  plan.makers = plan.makers.filter(({ id }) => pattern.test(id));
}
for (const refused of plan.refused) console.log(`not opened: ${refused}`);

const result = await compareBuilds(plan, {
  directories: { before: resolve(before), after: resolve(after) },
  jobs:
    options.jobs === undefined
      ? Math.max(1, Math.floor(availableParallelism() / 2))
      : whole_number("jobs", options.jobs),
  timeoutMs: whole_number("timeout", options.timeout) * 1_000,
  examined: whole_number("examine", options.examine),
  approvals: await readApprovals(options.approved),
  progress: (line) => console.log(line),
});

await mkdir(options.out, { recursive: true });
const report = join(options.out, "report.md");
await Bun.write(report, reportText(result));
await Bun.write(join(options.out, "report.json"), JSON.stringify(result, null, 2));
const count = (kind: string) => result.groups.filter(({ symptom }) => symptom.kind === kind).length;
console.log(
  `${isClean(result) ? "Clean" : "Not clean"}: ${result.cases} cases, ${result.steps} steps; ` +
    `${count("difference")} kinds of difference, ${count("failure")} of crash or hang, ` +
    `${count("inconsistency")} of inconsistency. See ${report}.`,
);
process.exitCode = isClean(result) ? 0 : 1;
