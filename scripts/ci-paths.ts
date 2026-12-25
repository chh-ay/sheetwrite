// Which CI jobs a pull request needs (.github/workflows/ci.yml, "Changed Paths").
// Every changed path names the job groups it can break, and the pull request
// runs all of them together. A path no rule knows runs everything. A push to
// develop always runs everything, so a wrong rule here shows after the merge.

import { readFileSync } from "node:fs";
import { basename, dirname } from "node:path";

/** Each group is one or more jobs of ci.yml. Preflight, which lints all code, always runs. */
const JOB_GROUPS = [
  /** Rust Tests & Coverage. */
  "rust",
  /** Unit Tests, Unit Tests & Coverage, Type Checks & Generated Docs. */
  "unit",
  /** Delivery Size. */
  "size",
  /** Packed Consumers, Bundler Consumers. */
  "consumers",
  /** Benchmark Smoke. */
  "bench",
  /** Production Docs. */
  "docs",
  /** The first shard of Browser Smoke. */
  "browser-sample",
  /** Every shard of Browser Smoke. */
  "browser",
] as const;
type JobGroup = (typeof JOB_GROUPS)[number];

/** Browser Smoke splits the browser tests into this many jobs. */
const BROWSER_SHARDS = 6;
/** The crate with the engine's WASM. */
const ENGINE_WASM_CRATE = "sheetwrite-wasm";
/** The crate type of a WASM module: the packages ship every one of them. */
const WASM_MODULE = "cdylib";

const EVERYTHING: readonly JobGroup[] = JOB_GROUPS;
const WITHOUT_RUST = JOB_GROUPS.filter((group) => group !== "rust");

/** The first pattern that matches a path decides. */
const RULES: readonly (readonly [RegExp, readonly JobGroup[]])[] = [
  // Preflight checks these.
  [/^\.changeset\//, []],
  [/^\.github\/ISSUE_TEMPLATE\//, []],
  [/^\.github\/(?:CODEOWNERS|dependabot\.yml)$/, []],
  [/^(?:CONTRIBUTING|GLOSSARY|SECURITY|SUPPORT)\.md$/, []],
  [/^docs\/contributing\/[^/]+\.md$/, []],
  [/^scripts\/README\.md$/, []],
  [/^\.typos\.toml$/, []],
  [/^scripts\/ts-file-size-ceilings\.json$/, []],
  [
    /^scripts\/rust-(?:lint(?:-baseline\.json|\.ts)|shape-exceptions\.json|dense-functions\.ts)$/,
    [],
  ],

  // Tests, and scripts only a developer runs.
  [/^crates\/[^/]+\/tests\//, ["rust"]],
  // The crates compile files from here in (ci-paths.test.ts).
  [/^test\/(?:conformance|fixtures)\//, ["rust", "unit"]],
  [/^test\/browser\//, ["unit", "browser"]],
  [/^test\//, ["unit"]],
  [/^packages\/[^/]+\/tests?\//, ["unit"]],
  [/^bench\/test\//, ["unit"]],
  [/^scripts\/[^/]+\.test\.ts$/, ["unit"]],
  [/^scripts\/engine-compare\//, ["unit"]],
  [/^scripts\/(?:engine-compare|excel-score|core-edits|export-calls)\.ts$/, ["unit"]],
  // Knip runs in Type Checks & Generated Docs.
  [/^\.knip\.json$/, ["unit"]],

  [/^bench\//, ["unit", "bench", "docs"]],
  [/^docs\/src\/content\//, ["unit", "docs", "browser-sample"]],
  [/^docs\//, ["unit", "docs", "browser"]],
  // The xlsx crate compiles this list in.
  [/^packages\/xlsx\/src\/model\/dax-functions\.ts$/, EVERYTHING],
  [/^packages\//, WITHOUT_RUST],
  // The exports are the packages' interface to the engine.
  [/^crates\/wasm\//, EVERYTHING],
];
/** A crate only the engine's WASM links: every browser test uses the engine, so one shard samples it. */
const ENGINE_JOBS: readonly JobGroup[] = ["rust", "unit", "size", "browser-sample"];
/** A crate in another WASM module, such as queries: its few browser tests can be in any shard. */
const MODULE_JOBS: readonly JobGroup[] = ["rust", "unit", "size", "browser"];
/** Rust that no published package contains. */
const NATIVE_JOBS: readonly JobGroup[] = ["rust"];

export interface RustLinks {
  /** For the folder of each crate, the WASM modules that contain it, by crate name. */
  readonly modules_of: ReadonlyMap<string, readonly string[]>;
  /** Whether Cargo.lock changed a package that a WASM module contains. */
  readonly lock_reaches_wasm: boolean;
}

function groups_of(path: string, rust: RustLinks): readonly JobGroup[] {
  const rule = RULES.find(([pattern]) => pattern.test(path));
  if (rule) return rule[1];
  if (path === "Cargo.lock") return rust.lock_reaches_wasm ? EVERYTHING : NATIVE_JOBS;

  const modules = rust.modules_of.get(/^crates\/([^/]+)\//.exec(path)?.[1] ?? "");
  if (modules === undefined) return EVERYTHING;
  if (modules.length === 0) return NATIVE_JOBS;
  return modules.every((name) => name === ENGINE_WASM_CRATE) ? ENGINE_JOBS : MODULE_JOBS;
}

/** The job groups a change needs; everything for an empty list, which says nothing. */
export function jobGroups(paths: readonly string[], rust: RustLinks): ReadonlySet<JobGroup> {
  if (paths.length === 0) return new Set(EVERYTHING);
  return new Set(paths.flatMap((path) => groups_of(path, rust)));
}

/** The "Changed Paths" job's outputs, which the `if` of each job and Required CI read. */
export function jobOutputs(groups: ReadonlySet<JobGroup>): Readonly<Record<string, string>> {
  const all_shards = Array.from({ length: BROWSER_SHARDS }, (_, index) => index + 1);
  const browser = groups.has("browser") || groups.has("browser-sample");
  // The browser jobs open the built docs, and all but the Rust tests need the packages.
  const docs = groups.has("docs") || browser;
  const artifacts = docs || [...groups].some((group) => group !== "rust");

  return {
    rust: String(groups.has("rust")),
    artifacts: String(artifacts),
    unit: String(groups.has("unit")),
    size: String(groups.has("size")),
    consumers: String(groups.has("consumers")),
    bench: String(groups.has("bench")),
    docs: String(docs),
    browser: String(browser),
    browser_shards: JSON.stringify(groups.has("browser") ? all_shards : all_shards.slice(0, 1)),
    browser_total: String(BROWSER_SHARDS),
  };
}

export interface Crate {
  readonly folder: string;
  readonly name: string;
  readonly crate_types: readonly string[];
  /** Without those that only its tests use. */
  readonly dependencies: readonly string[];
}

interface DependencyTables {
  readonly dependencies?: object;
  readonly "build-dependencies"?: object;
}

interface CrateManifest extends DependencyTables {
  readonly package: { readonly name: string };
  readonly lib?: { readonly "crate-type"?: readonly string[] };
  readonly target?: Readonly<Record<string, DependencyTables>>;
}

/** The crate in `folder`, from the text of its Cargo.toml. */
export function crateOf(folder: string, manifest_text: string): Crate {
  const manifest = Bun.TOML.parse(manifest_text) as CrateManifest;
  const tables = [manifest, ...Object.values(manifest.target ?? {})];
  return {
    folder,
    name: manifest.package.name,
    crate_types: manifest.lib?.["crate-type"] ?? [],
    dependencies: tables.flatMap((table) =>
      Object.keys({ ...table.dependencies, ...table["build-dependencies"] }),
    ),
  };
}

/** The names of the crates that are built into a WASM module of their own. */
export function wasmModules(crates: readonly Crate[]): readonly string[] {
  const modules = crates
    .filter(({ crate_types }) => crate_types.includes(WASM_MODULE))
    .map(({ name }) => name);

  if (!modules.includes(ENGINE_WASM_CRATE))
    throw new Error(`crates/ has no ${WASM_MODULE} crate ${ENGINE_WASM_CRATE}`);
  return modules;
}

/** Which WASM modules contain each crate of the workspace. */
export function modulesOfCrates(crates: readonly Crate[]): RustLinks["modules_of"] {
  const by_name = new Map(crates.map((found) => [found.name, found]));
  const reached_from = (module: string): ReadonlySet<string> => {
    const reached = new Set([module]);
    // A set also yields what is added to it on the way.
    for (const name of reached)
      for (const dependency of by_name.get(name)?.dependencies ?? []) reached.add(dependency);

    return reached;
  };
  const modules = wasmModules(crates).map((name) => ({ name, reached: reached_from(name) }));

  return new Map(
    crates.map(({ folder, name }) => [
      folder,
      modules.filter(({ reached }) => reached.has(name)).map((module) => module.name),
    ]),
  );
}

interface LockedPackage {
  readonly name: string;
  readonly version: string;
  readonly checksum?: string;
  /** "name", or "name version" where the lock file holds several versions. */
  readonly dependencies?: readonly string[];
}

/** Every package the WASM modules reach in a Cargo.lock, with version and checksum. */
export function lockedForWasm(lock: string, modules: readonly string[]): string {
  const { package: packages = [] } = Bun.TOML.parse(lock) as { package?: LockedPackage[] };
  const reached = new Set<LockedPackage>();
  const visit = (wanted: string): void => {
    const [name, version] = wanted.split(" ");
    for (const found of packages) {
      if (found.name !== name || (version !== undefined && found.version !== version)) continue;
      if (reached.has(found)) continue;

      reached.add(found);
      for (const dependency of found.dependencies ?? []) visit(dependency);
    }
  };

  for (const module of modules) visit(module);
  return [...reached]
    .map(({ name, version, checksum }) => `${name} ${version} ${checksum ?? ""}`)
    .sort()
    .join("\n");
}

function output_of(...command: string[]): string {
  const result = Bun.spawnSync(command, { stderr: "pipe", stdout: "pipe" });
  if (result.exitCode !== 0)
    throw new Error(`${command.join(" ")} failed: ${result.stderr.toString().trim()}`);
  return result.stdout.toString();
}

/** The groups for the change from `base` to the checked out commit. */
function changed_groups(base: string): ReadonlySet<JobGroup> {
  // Both names of a renamed file count.
  const paths = output_of("git", "diff", "--name-only", "--no-renames", "-z", base, "HEAD")
    .split("\0")
    .filter(Boolean);
  const crates = [...new Bun.Glob("crates/*/Cargo.toml").scanSync()].map((path) =>
    crateOf(basename(dirname(path)), readFileSync(path, "utf8")),
  );
  const locked_at = (commit: string) =>
    lockedForWasm(output_of("git", "show", `${commit}:Cargo.lock`), wasmModules(crates));

  return jobGroups(paths, {
    modules_of: modulesOfCrates(crates),
    lock_reaches_wasm: paths.includes("Cargo.lock") && locked_at(base) !== locked_at("HEAD"),
  });
}

if (import.meta.main) {
  // In a pull request's run, HEAD is its merge into the base branch, so the
  // first parent is the base. `bun scripts/ci-paths.ts <commit>` compares with any other.
  const [base] = process.argv.slice(2);
  const compares = base !== undefined || process.env.GITHUB_EVENT_NAME === "pull_request";
  const groups = compares ? changed_groups(base ?? "HEAD^1") : new Set(EVERYTHING);
  for (const [name, value] of Object.entries(jobOutputs(groups))) console.log(`${name}=${value}`);
}
