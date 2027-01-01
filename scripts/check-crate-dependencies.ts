import { existsSync, readFileSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { relative, resolve } from "node:path";

import { type CrateModules, type ModuleUse, readCrateModules } from "./rust-modules.js";
import { captureProcess, readJson } from "./script-io.js";

/**
 * Keeps the Rust crates layered:
 *
 * - a crate depends only on the crates `CRATE_RULES` allows it;
 * - only a crate marked `usesJavaScript` depends on a JavaScript binding, itself or through
 *   another package;
 * - inside a crate, a dependency cycle between modules can only shrink: no module joins it, and
 *   no module in it uses another one that it didn't use before.
 *   `scripts/rust-module-cycles.json` lists today's cycles.
 *
 *   bun scripts/check-crate-dependencies.ts            check
 *   bun scripts/check-crate-dependencies.ts --update   record cycles that became smaller
 */
interface CrateRule {
  /** The crates under `crates/` it may depend on. */
  dependsOn: readonly string[];
  usesJavaScript: boolean;
}

/**
 * Every crate under `crates/`, by folder. A new crate adds its row here. A crate that exports to
 * JavaScript itself stops when its exports move to a crate of their own.
 */
const CRATE_RULES: Readonly<Record<string, CrateRule>> = {
  base: { dependsOn: [], usesJavaScript: false },
  "command-line": {
    dependsOn: ["base", "document", "engine", "xlsx"],
    usesJavaScript: false,
  },
  delimited: { dependsOn: ["base"], usesJavaScript: false },
  document: { dependsOn: ["base"], usesJavaScript: false },
  engine: {
    dependsOn: ["base", "delimited", "document", "xlsx", "zip"],
    usesJavaScript: false,
  },
  history: { dependsOn: ["base", "document"], usesJavaScript: false },
  queries: { dependsOn: ["base", "delimited", "document"], usesJavaScript: false },
  wasm: { dependsOn: ["base", "delimited", "document", "engine"], usesJavaScript: true },
  "wasm-history": { dependsOn: ["base", "document", "history"], usesJavaScript: true },
  "wasm-queries": { dependsOn: ["base", "document", "queries"], usesJavaScript: true },
  xlsx: { dependsOn: ["base", "document", "zip"], usesJavaScript: false },
  zip: { dependsOn: ["base"], usesJavaScript: false },
};

const JAVASCRIPT_PACKAGE = /^(?:wasm-bindgen|js-sys|web-sys)(?:-|$)/u;

/** The parts of `cargo metadata`'s output that the check reads. */
export interface CargoMetadata {
  packages: {
    id: string;
    name: string;
    manifest_path: string;
    targets: { kind: string[]; src_path: string }[];
  }[];
  workspace_members: string[];
  resolve: {
    nodes: { id: string; deps: { pkg: string; dep_kinds: { kind: string | null }[] }[] }[];
  };
}

/** The packages each package needs to build and run, tests and build scripts left out. */
function runtime_dependencies(metadata: CargoMetadata): Map<string, string[]> {
  return new Map(
    metadata.resolve.nodes.map(({ id, deps }) => [
      id,
      deps
        .filter(({ dep_kinds }) => dep_kinds.some(({ kind }) => kind === null))
        .map(({ pkg }) => pkg),
    ]),
  );
}

/** The folder of a crate under `crates/`. */
function crate_folder(manifest_path: string): string {
  return /([^/\\]+)[/\\]Cargo\.toml$/u.exec(manifest_path)?.[1] ?? manifest_path;
}

/** The shortest dependency path from a crate to a JavaScript package, by package name. */
function path_to_javascript(
  start: string,
  dependencies: ReadonlyMap<string, string[]>,
  names: ReadonlyMap<string, string>,
  crates: ReadonlySet<string>,
): string[] | undefined {
  const queue: string[][] = [[start]];
  const seen = new Set([start]);
  for (const path of queue) {
    for (const next of dependencies.get(path.at(-1) ?? "") ?? []) {
      // Another crate of the workspace answers for its own dependencies.
      if (seen.has(next) || crates.has(next)) continue;
      seen.add(next);
      const longer = [...path, next];
      if (JAVASCRIPT_PACKAGE.test(names.get(next) ?? "")) {
        return longer.slice(1).map((id) => names.get(id) ?? id);
      }
      queue.push(longer);
    }
  }
  return undefined;
}

/** The ways the workspace's crates break `rules`, and the rules no crate needs any more. */
export function crateDependencyIssues(
  metadata: CargoMetadata,
  rules: Readonly<Record<string, CrateRule>>,
): string[] {
  const names = new Map(metadata.packages.map(({ id, name }) => [id, name]));
  const crates = new Set(metadata.workspace_members);
  const folders = new Map(
    metadata.packages
      .filter(({ id }) => crates.has(id))
      .map(({ id, manifest_path }) => [id, crate_folder(manifest_path)]),
  );
  const dependencies = runtime_dependencies(metadata);
  const issues: string[] = [];

  for (const [id, folder] of folders) {
    const rule = rules[folder];
    if (rule === undefined) {
      issues.push(
        `crates/${folder} has no row in CRATE_RULES (scripts/check-crate-dependencies.ts)`,
      );
      continue;
    }
    const used = (dependencies.get(id) ?? []).flatMap(
      (dependency) => folders.get(dependency) ?? [],
    );
    for (const dependency of used) {
      if (rule.dependsOn.includes(dependency)) continue;
      issues.push(
        `crates/${folder}/Cargo.toml depends on crates/${dependency}; it may use ${rule.dependsOn.join(", ") || "no other crate"}`,
      );
    }
    for (const allowed of rule.dependsOn) {
      if (!used.includes(allowed)) {
        issues.push(
          `crates/${folder} no longer depends on ${allowed}; take it out of its row in CRATE_RULES`,
        );
      }
    }

    const javascript = path_to_javascript(id, dependencies, names, crates);
    if (javascript !== undefined && !rule.usesJavaScript) {
      issues.push(
        `crates/${folder}/Cargo.toml depends on JavaScript through ${javascript.join(" -> ")}; exports and conversions belong in a crate that may`,
      );
    }
    if (javascript === undefined && rule.usesJavaScript) {
      issues.push(
        `crates/${folder} no longer uses JavaScript; set usesJavaScript to false in CRATE_RULES`,
      );
    }
  }
  for (const folder of Object.keys(rules)) {
    if (![...folders.values()].includes(folder)) {
      issues.push(`crates/${folder} is gone; take its row out of CRATE_RULES`);
    }
  }
  return issues;
}

/** The uses on a shortest way from one module to another, by module name. */
type Ways = ReadonlyMap<string, ReadonlyMap<string, readonly ModuleUse[]>>;

/** For each module, a shortest way to every module it uses, itself or through others. */
function ways_between(crate: CrateModules): Ways {
  const uses_of = new Map(
    crate.modules.map((module) => [module, crate.uses.filter(({ from }) => from === module)]),
  );
  return new Map(
    crate.modules.map((start) => {
      const ways = new Map<string, readonly ModuleUse[]>();
      const queue: (readonly ModuleUse[])[] = [[]];
      for (const way of queue) {
        for (const use of uses_of.get(way.at(-1)?.to ?? start) ?? []) {
          if (ways.has(use.to)) continue;
          ways.set(use.to, [...way, use]);
          queue.push([...way, use]);
        }
      }
      return [start, ways];
    }),
  );
}

/** Modules that all depend on each other: for each one, the others of them that it uses. */
export type ModuleCycle = Readonly<Record<string, readonly string[]>>;

/** The cycles of a crate, each sorted by module, the largest first. */
export function moduleCycles(crate: CrateModules): ModuleCycle[] {
  const ways = ways_between(crate);
  const cycles = new Map<string, ModuleCycle>();
  for (const start of crate.modules) {
    const members = crate.modules
      .filter((other) => ways.get(start)?.has(other) && ways.get(other)?.has(start))
      .sort();
    if (members.length === 0 || cycles.has(members.join())) continue;
    const uses_of = (module: string) =>
      members.filter((other) => crate.uses.some(({ from, to }) => from === module && to === other));
    cycles.set(
      members.join(),
      Object.fromEntries(members.map((module) => [module, uses_of(module)])),
    );
  }
  return [...cycles.values()].sort(
    (left, right) => Object.keys(right).length - Object.keys(left).length,
  );
}

const describe_use = ({ from, to, file, line, path }: ModuleUse): string =>
  `    ${from} uses ${to}: ${file}:${line} \`${path}\``;

/**
 * A message for each module that joined a cycle, so that no cycle of `allowed` holds them all, and
 * for each use between two modules of a cycle that `allowed` doesn't list.
 */
export function moduleCycleIssues(crate: CrateModules, allowed: readonly ModuleCycle[]): string[] {
  const ways = ways_between(crate);
  return moduleCycles(crate).flatMap((current) => {
    const cycle = Object.keys(current);
    const shared = (listed: ModuleCycle) => cycle.filter((module) => module in listed);
    const before = allowed.reduce<ModuleCycle>(
      (best, listed) => (shared(listed).length > shared(best).length ? listed : best),
      {},
    );
    const known = shared(before);
    const added = crate.uses.filter(
      ({ from, to }, at) =>
        from !== to &&
        known.includes(from) &&
        known.includes(to) &&
        !before[from]?.includes(to) &&
        crate.uses.findIndex((use) => use.from === from && use.to === to) === at,
    );
    const joined = cycle.filter((module) => !known.includes(module));
    const joined_issues = joined.map((module) => {
      const loops = (known.length > 0 ? known : [module]).map((member) => [
        ...(ways.get(module)?.get(member) ?? []),
        ...(member === module ? [] : (ways.get(member)?.get(module) ?? [])),
      ]);
      const shortest = loops.reduce((best, loop) => (loop.length < best.length ? loop : best));
      return `module ${module} joined a dependency cycle of ${cycle.length} modules:\n${shortest.map(describe_use).join("\n")}`;
    });
    const added_issues = added.map(
      (use) =>
        `module ${use.from} now also uses ${use.to}, in a dependency cycle of ${cycle.length} modules:\n${describe_use(use)}`,
    );
    return [...joined_issues, ...added_issues];
  });
}

const root = resolve(import.meta.dir, "..");
const cycles_path = resolve(root, "scripts/rust-module-cycles.json");

async function cargo_metadata(): Promise<CargoMetadata> {
  const command = [
    "cargo",
    "metadata",
    "--locked",
    "--all-features",
    "--filter-platform",
    "wasm32-unknown-unknown",
    "--format-version",
    "1",
  ];
  const output = await captureProcess(command, {
    cwd: root,
    stdin: "ignore",
    failure: ({ stderr, exitCode: exit_code }) =>
      [
        `\`${command.join(" ")}\` failed (exit ${exit_code}):`,
        stderr.trim(),
        "If Cargo.lock is out of date, run `cargo update --workspace` and commit Cargo.lock.",
        "Otherwise fix the Cargo.toml that cargo names above.",
      ].join("\n"),
  });
  return JSON.parse(output) as CargoMetadata;
}

/** Reads a crate's modules from its library's root file. */
function read_modules(crate: CargoMetadata["packages"][number]): CrateModules {
  const library = crate.targets.find(({ kind }) => kind.some((name) => name.endsWith("lib")));
  if (library === undefined) throw new Error(`${crate.manifest_path}: no library target`);
  return readCrateModules(relative(root, library.src_path).replaceAll("\\", "/"), (file) => {
    const path = resolve(root, file);
    return existsSync(path) ? readFileSync(path, "utf8") : undefined;
  });
}

async function main(): Promise<void> {
  let metadata: CargoMetadata;
  try {
    metadata = await cargo_metadata();
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    process.exitCode = 1;
    return;
  }
  const allowed = await readJson<Record<string, ModuleCycle[]>>(cycles_path);
  const issues = crateDependencyIssues(metadata, CRATE_RULES);
  const current: Record<string, ModuleCycle[]> = {};
  const crates = metadata.packages
    .filter(({ id }) => metadata.workspace_members.includes(id))
    .sort((left, right) => left.manifest_path.localeCompare(right.manifest_path));
  for (const crate of crates) {
    const folder = crate_folder(crate.manifest_path);
    const modules = read_modules(crate);
    const cycles = moduleCycles(modules);
    if (cycles.length > 0) current[folder] = cycles;
    issues.push(
      ...moduleCycleIssues(modules, allowed[folder] ?? []).map(
        (issue) => `crates/${folder}: ${issue}`,
      ),
    );
  }
  if (issues.length > 0) {
    process.stderr.write(`Rust crate dependencies:\n  ${issues.join("\n  ")}\n`);
    process.exitCode = 1;
    return;
  }

  const sizes = Object.entries(current).map(
    ([folder, cycles]) =>
      `${folder} ${cycles.map((cycle) => Object.keys(cycle).length).join(" + ")}`,
  );
  process.stdout.write(
    `Rust crates keep their layers; modules in dependency cycles: ${sizes.join(", ") || "none"}\n`,
  );
  if (JSON.stringify(current) === JSON.stringify(allowed)) return;
  const baseline = relative(root, cycles_path);
  if (process.argv.includes("--update")) {
    await writeFile(cycles_path, `${JSON.stringify(current, null, 2)}\n`);
    process.stdout.write(`Recorded the smaller cycles in ${baseline}\n`);
  } else {
    // As with the lint counts, one pull request after a batch of merges records the drop.
    process.stderr.write(`${baseline} allows more than the crates need; \`--update\` lowers it\n`);
  }
}

if (import.meta.main) await main();
