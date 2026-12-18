import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

import { captureProcess } from "./script-io.js";

/**
 * Splits the browser suite into CI shards of about equal running time.
 *
 *   bun scripts/browser-shards.ts <shard>/<count> <test-list-file>
 *       writes the Playwright test list (`--test-list`) of one shard
 *   bun scripts/browser-shards.ts --record <report.json>…
 *       rewrites the measured times from Playwright JSON reports, such as the
 *       `browser-timings-*` artifacts of a CI run
 *
 * Playwright's own `--shard` splits by test count, and the suite's spec files
 * differ in running time by more than ten times, so its shards finished minutes
 * apart. A unit here is one spec file in one project, as Playwright runs it in one
 * worker. Every unit `--list` reports goes to exactly one shard, the measured ones
 * longest first onto the least loaded shard; a unit with no measurement yet
 * (a new spec, or a spec in a new project) weighs the mean of the measured ones.
 */

const ROOT = resolve(import.meta.dir, "..");
const CONFIG = "test/browser/playwright.config.ts";
const TIMINGS_FILE = resolve(ROOT, "test/browser/shard-timings.json");
const MS_PER_SECOND = 1_000;

/** The parts of Playwright's JSON report this script reads. */
interface ReportSuite {
  readonly file: string;
  readonly specs?: readonly {
    readonly tests: readonly {
      readonly projectName: string;
      readonly results: readonly { readonly duration: number }[];
    }[];
  }[];
  readonly suites?: readonly ReportSuite[];
}

interface Report {
  readonly suites: readonly ReportSuite[];
}

/** A unit's name: its project and its file relative to the test directory, as a test list writes them. */
const unit_name = (project: string, file: string): string => `[${project}] › ${file}`;

/** Seconds each unit of the reports ran, summed over its tests and their results. */
function unit_seconds(reports: readonly Report[]): Map<string, number> {
  const seconds = new Map<string, number>();
  const visit = (suite: ReportSuite): void => {
    for (const spec of suite.specs ?? [])
      for (const test of spec.tests) {
        const name = unit_name(test.projectName, suite.file);
        const duration = test.results.reduce((total, result) => total + result.duration, 0);
        seconds.set(name, (seconds.get(name) ?? 0) + duration / MS_PER_SECOND);
      }
    for (const child of suite.suites ?? []) visit(child);
  };
  for (const report of reports) for (const suite of report.suites) visit(suite);
  return seconds;
}

/** Every unit of the suite, listed by Playwright itself. */
async function list_units(): Promise<readonly string[]> {
  const output = await captureProcess(
    ["bun", "x", "playwright", "test", "--config", CONFIG, "--list", "--reporter=json"],
    {
      cwd: ROOT,
      // The shard's own JSON report goes to this file; the list must reach stdout.
      env: { ...process.env, PLAYWRIGHT_JSON_OUTPUT_FILE: undefined },
      stdin: "ignore",
      failure: ({ stderr, exitCode: exit_code }) =>
        `playwright --list failed with exit code ${exit_code}: ${stderr.trim()}`,
    },
  );
  return [...unit_seconds([JSON.parse(output) as Report]).keys()].sort();
}

interface Shard {
  /** Expected running time, in seconds. */
  seconds: number;
  readonly units: string[];
}

/** `count` shards of the units, each unit in exactly one. */
function assign_shards(
  units: readonly string[],
  measured: Readonly<Record<string, number>>,
  count: number,
): readonly Shard[] {
  const known = units.flatMap((unit) => measured[unit] ?? []);
  const fallback =
    known.length === 0 ? 1 : known.reduce((total, seconds) => total + seconds, 0) / known.length;
  const weighted = units
    .map((unit) => ({ unit, seconds: measured[unit] ?? fallback }))
    .sort((a, b) => b.seconds - a.seconds || a.unit.localeCompare(b.unit));

  const shards: Shard[] = Array.from({ length: count }, () => ({ seconds: 0, units: [] }));
  for (const { unit, seconds } of weighted) {
    const lightest = shards.reduce((best, shard) => (shard.seconds < best.seconds ? shard : best));
    lightest.units.push(unit);
    lightest.seconds += seconds;
  }
  return shards;
}

function parse_shard(argument: string | undefined): { index: number; count: number } {
  const match = /^(\d+)\/(\d+)$/.exec(argument ?? "");
  const index = Number(match?.[1]);
  const count = Number(match?.[2]);
  if (!match || index < 1 || index > count) {
    throw new Error("Usage: bun scripts/browser-shards.ts <shard>/<count> <test-list-file>");
  }
  return { index, count };
}

async function main(args: readonly string[]): Promise<void> {
  if (args[0] === "--record") {
    const reports = args.slice(1).map((path) => JSON.parse(readFileSync(path, "utf8")) as Report);
    const seconds = Object.fromEntries(
      [...unit_seconds(reports)]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([unit, value]) => [unit, Math.round(value * 10) / 10]),
    );
    writeFileSync(TIMINGS_FILE, `${JSON.stringify(seconds, null, 2)}\n`);
    return;
  }

  const { index, count } = parse_shard(args[0]);
  const output = args[1];
  if (output === undefined) throw new Error("Name the file the shard's test list goes to");
  const measured = JSON.parse(readFileSync(TIMINGS_FILE, "utf8")) as Record<string, number>;
  const shards = assign_shards(await list_units(), measured, count);
  const shard = shards[index - 1];
  if (shard === undefined) throw new Error(`No shard ${index} of ${count}`);
  writeFileSync(output, `${shard.units.join("\n")}\n`);
  console.log(
    `Shard ${index}/${count}: ${shard.units.length} units, about ${Math.round(shard.seconds)} s of tests`,
  );
}

if (import.meta.main) {
  main(process.argv.slice(2)).catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
  });
}
