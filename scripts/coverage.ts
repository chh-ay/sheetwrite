import { mkdir, readFile, rm } from "node:fs/promises";
import { relative, resolve } from "node:path";

import { readJson, runInherited } from "./script-io.js";
import { COVERED_PACKAGE_TEST_ROOTS } from "./workspace-tooling.js";

type Language = "typescript" | "rust";
type Metric = "lines" | "functions" | "regions";

interface Counts {
  covered: number;
  total: number;
}

export interface FileCoverage {
  path: string;
  /** How often each line ran, by its number. */
  lines: Map<number, number>;
  functions: Counts;
  regions?: Counts;
}

export type Floor = Readonly<Partial<Record<Metric, number>>>;

/** `[start line, start column, end line, end column, count, file, expanded file, kind]` */
type LlvmRegion = readonly number[];

export interface LlvmReport {
  data: {
    functions: { name: string; count: number; filenames: string[]; regions: LlvmRegion[] }[];
  }[];
}

const CODE_REGION = 0;
const REGION_KIND = 7;

const root = resolve(import.meta.dir, "..");
const output_root = "test-results/coverage";

const TYPESCRIPT_SOURCES = /^packages\/(?:[^/]+\/src\/|wasm\/loader[^/]*\.mjs$)/u;
/** `tests.rs`, `*_tests.rs` and `tests/` hold only tests. */
const RUST_SOURCES = /^crates\/[^/]+\/src\/(?!(?:.*(?:\/|_))?tests(?:\.rs$|\/))/u;
const RUST_CRATES = [
  "base",
  "command-line",
  "document",
  "engine",
  "history",
  "queries",
  "delimited",
  "xlsx",
];

const covered = (counts: Iterable<number>): Counts => {
  const all = [...counts];
  return { covered: all.filter((count) => count > 0).length, total: all.length };
};

export function parseLcov(report: string, directory = root): FileCoverage[] {
  return report
    .split("end_of_record")
    .filter((record) => record.includes("SF:"))
    .map((record) => {
      const field = (name: string) => record.match(new RegExp(`^${name}:(.*)$`, "mu"))?.[1] ?? "";
      const lines = [...record.matchAll(/^DA:(\d+),(\d+)/gmu)].map(
        ([, line, count]) => [Number(line), Number(count)] as const,
      );
      return {
        path: relative(directory, resolve(directory, field("SF"))),
        lines: new Map(lines),
        functions: { covered: Number(field("FNH")), total: Number(field("FNF")) },
      };
    });
}

/**
 * One report of several runs. Bun doesn't say which functions ran, so the run that reached the most
 * functions of a file counts.
 */
export function mergeRuns(runs: readonly (readonly FileCoverage[])[]): FileCoverage[] {
  const merged = new Map<string, FileCoverage>();
  for (const file of runs.flat()) {
    const known = merged.get(file.path);
    if (known === undefined) {
      merged.set(file.path, file);
      continue;
    }
    for (const [line, count] of file.lines) {
      known.lines.set(line, (known.lines.get(line) ?? 0) + count);
    }
    known.functions = {
      covered: Math.max(known.functions.covered, file.functions.covered),
      total: Math.max(known.functions.total, file.functions.total),
    };
  }
  return [...merged.values()];
}

/**
 * Takes the tests inside a source file out, and counts a generic function once: the compiler reports
 * each of its instances.
 */
export function withoutInlineTests(
  files: readonly FileCoverage[],
  report: LlvmReport,
  directory = root,
): FileCoverage[] {
  const functions_by_file = Map.groupBy(
    report.data.flatMap((data) => data.functions),
    (entry) => relative(directory, entry.filenames[0] ?? ""),
  );
  return files.map(({ path, lines }) => {
    // A path segment `tests` is `5tests` in a mangled name.
    const { tests = [], product = [] } = Object.groupBy(
      functions_by_file.get(path) ?? [],
      (entry) => (entry.name.includes("5tests") ? "tests" : "product"),
    );
    const test_lines = new Set<number>();
    for (const [start = 0, , end = 0] of tests.flatMap((entry) => entry.regions)) {
      for (let line = start; line <= end; line++) test_lines.add(line);
    }

    const functions = new Map<string, number>();
    const regions = new Map<string, number>();
    const add = (counts: Map<string, number>, place: string, count: number) =>
      counts.set(place, (counts.get(place) ?? 0) + count);
    for (const entry of product) {
      add(functions, String(entry.regions[0]?.slice(0, 2)), entry.count);
      for (const region of entry.regions) {
        if (region[REGION_KIND] === CODE_REGION) {
          add(regions, String(region.slice(0, 4)), region[4] ?? 0);
        }
      }
    }
    return {
      path,
      lines: new Map([...lines].filter(([line]) => !test_lines.has(line))),
      functions: covered(functions.values()),
      regions: covered(regions.values()),
    };
  });
}

/** Each metric of all files together that is below its floor, as messages. */
export function belowFloor(files: readonly FileCoverage[], floor: Floor): string[] {
  return (Object.keys(floor) as Metric[]).flatMap((metric) => {
    const counts = files.map((file) =>
      metric === "lines" ? covered(file.lines.values()) : file[metric],
    );
    const reached = counts.reduce((sum, count) => sum + (count?.covered ?? 0), 0);
    const total = counts.reduce((sum, count) => sum + (count?.total ?? 0), 0);
    const percent = total === 0 ? 0 : (reached * 100) / total;
    const minimum = floor[metric] ?? 0;
    console.log(`${metric}: ${percent.toFixed(2)}% (${reached}/${total}), floor ${minimum}%`);
    return percent < minimum
      ? [`${metric} coverage ${percent.toFixed(2)}% is below the ${minimum}% floor`]
      : [];
  });
}

async function typescript_files(): Promise<FileCoverage[]> {
  const runs = {
    unified: [...COVERED_PACKAGE_TEST_ROOTS],
    "loader-default": [
      "packages/core/test/wasm-loader.test.mjs",
      "--test-name-pattern",
      "packaged default binary",
    ],
  };
  const reports: FileCoverage[][] = [];
  for (const [name, tests] of Object.entries(runs)) {
    const directory = `${output_root}/typescript/${name}`;
    await runInherited(
      [
        "bun",
        "test",
        ...tests,
        "--coverage",
        "--coverage-reporter=lcov",
        `--coverage-dir=${directory}`,
      ],
      { cwd: root },
    );
    reports.push(parseLcov(await readFile(resolve(root, directory, "lcov.info"), "utf8")));
  }
  return mergeRuns(reports).filter(({ path }) => TYPESCRIPT_SOURCES.test(path));
}

async function rust_files(): Promise<FileCoverage[]> {
  const files: FileCoverage[] = [];
  for (const crate of RUST_CRATES) {
    const crate_options = ["--manifest-path", `crates/${crate}/Cargo.toml`];
    const cargo = (...command: string[]) =>
      runInherited(["cargo", "llvm-cov", ...command, ...crate_options], { cwd: root });
    const report = async (format: string, name: string): Promise<string> => {
      const path = `${output_root}/rust/${crate}-${name}`;
      const sources = ["--ignore-filename-regex", String.raw`\.cargo|\.rustup`];
      await cargo("report", ...sources, format, "--output-path", path);
      return resolve(root, path);
    };

    // CI restores the target folder from a cache, and `--no-report` keeps old profiles, which the
    // report would merge.
    await cargo("clean", "--workspace");
    await cargo("--no-report");
    const lines = parseLcov(await readFile(await report("--lcov", "lcov.info"), "utf8"));
    const llvm = await readJson<LlvmReport>(await report("--json", "llvm.json"));
    files.push(...withoutInlineTests(lines, llvm));
  }
  return files.filter(({ path }) => RUST_SOURCES.test(path));
}

if (import.meta.main) {
  const language: Language = process.argv[2] === "rust" ? "rust" : "typescript";
  await rm(resolve(root, output_root, language), { recursive: true, force: true });
  await mkdir(resolve(root, output_root, language), { recursive: true });

  const floors = await readJson<Record<Language, Floor>>(
    resolve(root, "scripts/coverage-thresholds.json"),
  );
  const files = await (language === "rust" ? rust_files() : typescript_files());
  const failures = belowFloor(files, floors[language]);
  if (failures.length > 0) throw new Error(failures.join("\n"));
}
