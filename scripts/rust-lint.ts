import { readFile, writeFile } from "node:fs/promises";
import { relative, resolve } from "node:path";

import { type DenseFunction, denseFunctions } from "./rust-dense-functions.js";
import { countJavaScriptThrows } from "./rust-modules.js";
import { runInherited } from "./script-io.js";

/**
 * Runs Clippy over every Rust crate and target that ships, and compares the
 * warnings with scripts/rust-lint-baseline.json, one count per crate and lint.
 *
 * The crates share one lint set (docs/contributing/rust.md). Lints that still
 * have violations stay at "warn" while they are fixed; this check keeps their
 * counts from rising and makes each fix lower the baseline in the same change.
 *
 *   bun scripts/rust-lint.ts            check against the baseline
 *   bun scripts/rust-lint.ts --update   write the current counts as the baseline,
 *                                       and lower the shape exceptions
 *   bun scripts/rust-lint.ts --report   print the counts as a Markdown table
 *
 * It also checks the shape of the crates' files (check_shape below), against
 * scripts/rust-shape-exceptions.json.
 */
const root = resolve(import.meta.dir, "..");
const baseline_path = resolve(root, "scripts/rust-lint-baseline.json");
const shape_exceptions_path = resolve(root, "scripts/rust-shape-exceptions.json");

const CRATES = {
  base: "crates/base",
  "command-line": "crates/command-line",
  document: "crates/document",
  engine: "crates/engine",
  history: "crates/history",
  queries: "crates/queries",
  delimited: "crates/delimited",
  wasm: "crates/wasm",
  xlsx: "crates/xlsx",
} as const;
type CrateName = keyof typeof CRATES;

const WASM_TARGET = ["--target", "wasm32-unknown-unknown", "--lib"];

/** The builds `bun run lint:rust` covers: native with tests, and the shipped WASM library. */
const CLIPPY_RUNS: readonly { crate: CrateName; args: readonly string[] }[] = [
  { crate: "base", args: ["--all-targets"] },
  { crate: "base", args: WASM_TARGET },
  // A native program, so there is no WASM build of it.
  { crate: "command-line", args: ["--all-targets"] },
  { crate: "document", args: ["--all-targets"] },
  { crate: "document", args: WASM_TARGET },
  { crate: "engine", args: ["--all-targets"] },
  { crate: "engine", args: WASM_TARGET },
  { crate: "history", args: ["--all-targets"] },
  { crate: "history", args: WASM_TARGET },
  { crate: "queries", args: ["--all-targets"] },
  { crate: "queries", args: WASM_TARGET },
  { crate: "delimited", args: ["--all-targets"] },
  { crate: "delimited", args: WASM_TARGET },
  { crate: "wasm", args: WASM_TARGET },
  { crate: "xlsx", args: ["--all-targets"] },
  { crate: "xlsx", args: WASM_TARGET },
];

type Counts = Record<CrateName, Record<string, number>>;

interface Finding {
  crate: CrateName;
  lint: string;
  level: string;
  location: string;
  text: string;
}

interface CompilerMessage {
  reason: string;
  manifest_path?: string;
  message?: {
    level: string;
    rendered: string | null;
    code: { code: string } | null;
    spans: { is_primary: boolean; file_name: string; line_start: number; column_start: number }[];
  };
}

/** Fails unless every crate takes the workspace's lint set and sets none of its own. */
async function check_workspace_lints(): Promise<void> {
  const own: string[] = [];
  for (const dir of Object.values(CRATES)) {
    const manifest = await readFile(resolve(root, dir, "Cargo.toml"), "utf8");
    if (!/^\[lints\]\nworkspace = true$/m.test(manifest) || /^\[lints\./m.test(manifest)) {
      own.push(dir);
    }
  }
  if (own.length > 0) {
    throw new Error(
      `${own.join(", ")} must take the root Cargo.toml's lint set: ` +
        "`[lints]` with `workspace = true` and no `[lints.*]` table.",
    );
  }
}

/**
 * rustc lints that still have violations. CI builds and tests the crates with
 * `RUSTFLAGS="-D warnings"`, so a rustc lint at "warn" in the `[lints]` tables
 * would fail every build. The tables set these to "allow" instead, and the
 * Clippy runs here turn them back to warnings so the baseline counts them
 * like the Clippy lints. A lint leaves this list when it reaches zero and is
 * set to "deny" in the tables.
 */
const COUNTED_RUSTC_LINTS: readonly string[] = [];

async function run_clippy(crate: CrateName, args: readonly string[]): Promise<Finding[]> {
  const manifest = resolve(root, CRATES[crate], "Cargo.toml");
  const command = [
    "cargo",
    "clippy",
    "--quiet",
    "--message-format=json",
    "--manifest-path",
    manifest,
    ...args,
    "--",
    ...COUNTED_RUSTC_LINTS.flatMap((lint) => ["--warn", lint]),
  ];
  const child = Bun.spawn(command, { cwd: root, stdout: "pipe", stderr: "pipe" });
  const [stdout, stderr, exit_code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);

  const findings = stdout
    .split("\n")
    .filter((line) => line.startsWith("{"))
    .flatMap((line) => finding_of(JSON.parse(line) as CompilerMessage, crate, manifest));
  const has_error = findings.some(({ level }) => level === "error");
  if (exit_code !== 0 && !has_error) {
    throw new Error(`${command.join(" ")} failed (exit ${exit_code}):\n${stderr}`);
  }
  return findings;
}

function finding_of(entry: CompilerMessage, crate: CrateName, manifest: string): Finding[] {
  const { message } = entry;
  if (entry.reason !== "compiler-message" || message === undefined) return [];
  if (entry.manifest_path !== manifest) return [];
  if (message.level !== "warning" && message.level !== "error") return [];

  const span = message.spans.find(({ is_primary }) => is_primary);
  // Summaries such as "N warnings emitted" have no code and no span.
  if (span === undefined && message.code === null) return [];
  const location =
    span === undefined
      ? CRATES[crate]
      : `${relative(root, resolve(root, CRATES[crate], span.file_name))}:${span.line_start}:${span.column_start}`;

  return [
    {
      crate,
      lint: message.code?.code ?? "(no lint name)",
      level: message.level,
      location,
      text: message.rendered ?? "",
    },
  ];
}

/** One finding per place: the same line seen by several builds counts once. */
async function collect_findings(): Promise<Finding[]> {
  const unique = new Map<string, Finding>();
  for (const { crate, args } of CLIPPY_RUNS) {
    for (const finding of await run_clippy(crate, args)) {
      unique.set(`${finding.crate}|${finding.lint}|${finding.location}`, finding);
    }
  }
  return [...unique.values()];
}

function count_findings(findings: readonly Finding[]): Counts {
  const counts = Object.fromEntries(Object.keys(CRATES).map((crate) => [crate, {}])) as Counts;
  for (const { crate, lint } of findings) counts[crate][lint] = (counts[crate][lint] ?? 0) + 1;
  for (const crate of Object.keys(counts) as CrateName[]) {
    counts[crate] = Object.fromEntries(
      Object.entries(counts[crate]).sort(([left], [right]) => left.localeCompare(right)),
    );
  }
  return counts;
}

/** The (crate, lint) pairs whose count differs from the baseline. */
function baseline_changes(
  current: Counts,
  baseline: Counts,
): { crate: CrateName; lint: string; was: number; now: number }[] {
  const changes = [];
  for (const crate of Object.keys(CRATES) as CrateName[]) {
    const lints = new Set([...Object.keys(current[crate]), ...Object.keys(baseline[crate] ?? {})]);
    for (const lint of lints) {
      const was = baseline[crate]?.[lint] ?? 0;
      const now = current[crate][lint] ?? 0;
      if (was !== now) changes.push({ crate, lint, was, now });
    }
  }
  return changes;
}

function markdown_report(counts: Counts): string {
  const lints = [
    ...new Set(Object.values(counts).flatMap((by_lint) => Object.keys(by_lint))),
  ].sort();
  const crates = Object.keys(CRATES) as CrateName[];
  const totals = crates.map((crate) =>
    Object.values(counts[crate]).reduce((sum, count) => sum + count, 0),
  );

  const rows = lints.map(
    (lint) => `| \`${lint}\` | ${crates.map((crate) => counts[crate][lint] ?? 0).join(" | ")} |`,
  );
  return [
    `| Lint | ${crates.join(" | ")} |`,
    `|---|${crates.map(() => "--:").join("|")}|`,
    ...rows,
    `| **Total** | ${totals.map((total) => `**${total}**`).join(" | ")} |`,
  ].join("\n");
}

/**
 * Spelling in the crates (.typos.toml) and the licenses, bans and sources of
 * their dependencies (deny.toml). `bun scripts/install-tools.ts rust-checks`
 * installs both tools at their reviewed versions.
 */
async function run_supply_checks(): Promise<void> {
  const crate_dirs = Object.values(CRATES).map((dir) => resolve(root, dir));
  const commands: string[][] = [
    [
      "typos",
      "--config",
      resolve(root, ".typos.toml"),
      ...crate_dirs.map((dir) => resolve(dir, "src")),
    ],
    [
      "cargo",
      "deny",
      "--manifest-path",
      resolve(root, "Cargo.toml"),
      "--workspace",
      "check",
      "licenses",
      "bans",
      "sources",
    ],
  ];
  for (const command of commands) {
    await runInherited(command, { cwd: root }).catch((error: unknown) => {
      throw new Error(
        `${error instanceof Error ? error.message : String(error)}; ` +
          "install the reviewed tools with `bun scripts/install-tools.ts rust-checks`.",
      );
    });
  }
}

/** A source file's size target, without its `#[cfg(test)]` code; over it, review asks for a split. */
const FILE_LINES_TARGET = 800;
/** A source file's hard cap, without its `#[cfg(test)]` code. */
const FILE_LINES_CAP = 1_500;
/** A test file's hard cap. */
const TEST_FILE_LINES_CAP = 1_000;

/**
 * The files that broke a shape rule when it was adopted, each with a count
 * that may only go down: `--update` lowers a ceiling or drops an entry once
 * its file complies, and never adds one.
 */
interface ShapeExceptions {
  /** Files over their line cap: their size. */
  lines: Record<string, number>;
  /** Files whose tests are still inline: their inline test modules. */
  inline_tests: Record<string, number>;
  /** `x.rs` files not yet moved into `x/`: their `x_*.rs` siblings. */
  flat_modules: Record<string, number>;
  /** Files with `pub use` lists: the statements that name more than one item. */
  grouped_reexports: Record<string, number>;
  /**
   * Files that throw to JavaScript from inside Rust. Clippy can't forbid it: the code that
   * `#[wasm_bindgen]` generates calls the same functions.
   */
  javascript_throws: Record<string, number>;
  /** Files with long functions that have no blank line: how many. */
  dense_functions: Record<string, number>;
}

type ShapeRule = keyof ShapeExceptions;

/** What each rule asks of a file that breaks it. */
const SHAPE_FIXES: Record<ShapeRule, string> = {
  lines: "over its line cap; move code into its own module",
  inline_tests: "tests belong in a sibling tests.rs or <module>_tests.rs",
  flat_modules: "move x.rs and its x_*.rs files into x/",
  grouped_reexports: "give each re-exported item its own `pub use` line",
  javascript_throws:
    "return `Result<_, JsError>` from the export; a throw inside Rust leaves its store borrowed, and every later call on it fails",
  dense_functions: "put a blank line between the steps of each new one",
};

const GROUPED_REEXPORT = /^\s*pub(\([\w:]+\))?\s+use\s+[^;]*\{[^;}]*,[^;]*;/gm;

interface ShapeFile {
  path: string;
  text: string;
}

/** A test file: `tests.rs`, `<module>_tests.rs`, or anything in a `tests/` folder. */
function is_test_file(path: string): boolean {
  return /(^|\/)(tests|\w+_tests)\.rs$/.test(path) || path.includes("/tests/");
}

const TEST_ATTRIBUTE = /^\s*#\[cfg\((all\()?test\b/;

/** The lines of `text` outside `#[cfg(test)]` items, and how many inline test modules it has. */
function split_test_code(text: string): { code_lines: number; inline_test_modules: number } {
  const lines = text.split("\n");
  let code_lines = 0;
  let inline_test_modules = 0;
  let line_index = 0;
  while (line_index < lines.length) {
    if (!TEST_ATTRIBUTE.test(lines[line_index] ?? "")) {
      code_lines += 1;
      line_index += 1;
      continue;
    }
    // Skip the attribute, any further attributes, then the item: one line
    // ending in `;`, or a block up to its closing brace.
    let depth = 0;
    let opened = false;
    while (line_index < lines.length) {
      const line = lines[line_index] ?? "";
      line_index += 1;
      if (/^\s*mod\s+\w+\s*\{/.test(line) && depth === 0) inline_test_modules += 1;
      for (const character of line) {
        if (character === "{") {
          depth += 1;
          opened = true;
        } else if (character === "}") {
          depth -= 1;
        }
      }
      if (opened ? depth <= 0 : line.trimEnd().endsWith(";")) break;
    }
  }
  return { code_lines, inline_test_modules };
}

async function read_crate_files(): Promise<ShapeFile[]> {
  const files: ShapeFile[] = [];
  for (const dir of Object.values(CRATES)) {
    for await (const name of new Bun.Glob("src/**/*.rs").scan({ cwd: resolve(root, dir) })) {
      const path = `${dir}/${name}`;
      files.push({ path, text: await readFile(resolve(root, path), "utf8") });
    }
  }
  return files.sort((left, right) => left.path.localeCompare(right.path));
}

/** The current shape of the crates, in the form of the exceptions it needs. */
function measure_shape(files: readonly ShapeFile[]): {
  needed: ShapeExceptions;
  over_target: string[];
  /** By file, the functions that `needed.dense_functions` counts. */
  dense: ReadonlyMap<string, readonly DenseFunction[]>;
} {
  const needed: ShapeExceptions = {
    lines: {},
    inline_tests: {},
    flat_modules: {},
    grouped_reexports: {},
    javascript_throws: {},
    dense_functions: {},
  };
  const dense = new Map<string, readonly DenseFunction[]>();
  const over_target: string[] = [];
  const paths = files.map(({ path }) => path);
  for (const { path, text } of files) {
    const test_file = is_test_file(path);
    const { code_lines, inline_test_modules } = split_test_code(text);
    const size = test_file ? text.split("\n").length : code_lines;
    const cap = test_file ? TEST_FILE_LINES_CAP : FILE_LINES_CAP;
    if (size > cap) needed.lines[path] = size;
    if (!test_file && size > FILE_LINES_TARGET) over_target.push(`${path} (${size})`);
    if (!test_file && inline_test_modules > 0) needed.inline_tests[path] = inline_test_modules;
    const grouped = text.match(GROUPED_REEXPORT)?.length ?? 0;
    if (grouped > 0) needed.grouped_reexports[path] = grouped;
    const throws = countJavaScriptThrows(text);
    if (throws > 0) needed.javascript_throws[path] = throws;

    const functions = denseFunctions(text);
    if (functions.length > 0) {
      needed.dense_functions[path] = functions.length;
      dense.set(path, functions);
    }
    const stem = path.replace(/\.rs$/, "");
    const siblings = paths.filter(
      (other) =>
        other.startsWith(`${stem}_`) &&
        !other.slice(stem.length + 1).includes("/") &&
        !is_test_file(other),
    ).length;
    if (siblings >= 2) needed.flat_modules[path] = siblings;
  }
  return { needed, over_target, dense };
}

/** The ways `needed` breaks `allowed`, and the entries `allowed` no longer needs. */
function compare_shape(
  needed: ShapeExceptions,
  allowed: ShapeExceptions,
  dense: ReadonlyMap<string, readonly DenseFunction[]>,
): { broken: string[]; stale: string[] } {
  const broken: string[] = [];
  const stale: string[] = [];
  for (const rule of Object.keys(SHAPE_FIXES) as ShapeRule[]) {
    for (const [path, count] of Object.entries(needed[rule])) {
      const ceiling = allowed[rule][path];
      if (ceiling === undefined || count > ceiling) {
        broken.push(`${path}: ${rule} ${count}, allowed ${ceiling ?? 0}; ${SHAPE_FIXES[rule]}`);
        if (rule !== "dense_functions") continue;
        for (const { name, line, length } of dense.get(path) ?? [])
          broken.push(`  ${path}:${line} ${name}: ${length} lines without a blank line`);
      } else if (count < ceiling) {
        stale.push(`${path}: ${rule} ${ceiling} -> ${count}`);
      }
    }
    for (const path of Object.keys(allowed[rule])) {
      if (needed[rule][path] === undefined) stale.push(`${path}: complies with ${rule} now`);
    }
  }
  return { broken, stale };
}

/**
 * File and module shape: line caps for source and test files (source files
 * counted without their `#[cfg(test)]` code), tests in sibling files, a
 * folder for a module with two or more `x_*.rs` parts, one item per
 * `pub use`, and a blank line between the steps of a long function. With
 * `update`, lowers the exceptions to what is still needed.
 */
async function check_shape(update: boolean): Promise<void> {
  const { needed, over_target, dense } = measure_shape(await read_crate_files());
  const allowed = JSON.parse(await readFile(shape_exceptions_path, "utf8")) as ShapeExceptions;
  const { broken, stale } = compare_shape(needed, allowed, dense);
  if (broken.length > 0) {
    throw new Error(`Rust file shape:\n  ${broken.join("\n  ")}`);
  }
  if (over_target.length > 0) {
    process.stderr.write(
      `Over ${FILE_LINES_TARGET} lines without tests; split before adding:\n  ${over_target.join("\n  ")}\n`,
    );
  }
  if (stale.length === 0) return;
  if (!update) {
    // A file may shrink under its ceiling while a stack of changes that
    // grows it is still open; `--update` records the lower ceiling later.
    process.stderr.write(
      `${relative(root, shape_exceptions_path)} allows more than the code needs; ` +
        `\`--update\` lowers it:\n  ${stale.join("\n  ")}\n`,
    );
    return;
  }
  // `needed` never exceeds `allowed` here, so it is the lowered list.
  await writeFile(shape_exceptions_path, `${JSON.stringify(needed, null, 2)}\n`);
  process.stdout.write(`Lowered ${relative(root, shape_exceptions_path)}\n`);
}

/**
 * All Rust lives under `crates/`, beside the workspace's root `Cargo.toml` and `Cargo.lock`, and
 * `crates/` holds no npm package: `packages/` ships what npm publishes, built from the crates.
 */
function check_layout(): void {
  const listed = Bun.spawnSync(["git", "ls-files", "-z"], { cwd: root, stdout: "pipe" });
  if (listed.exitCode !== 0) throw new Error("git ls-files failed");
  const misplaced = listed.stdout
    .toString()
    .split("\0")
    .filter((path) =>
      path.startsWith("crates/")
        ? /(?:^|\/)package\.json$/.test(path)
        : /\.rs$|\/Cargo\.(?:toml|lock)$/.test(path),
    );
  if (misplaced.length > 0) {
    throw new Error(
      `Rust files belong under crates/, npm packages under packages/:\n  ${misplaced.join("\n  ")}`,
    );
  }
}

async function main(): Promise<void> {
  const mode = process.argv[2];
  check_layout();
  await check_workspace_lints();
  await check_shape(mode === "--update");
  await run_supply_checks();
  const findings = await collect_findings();

  const errors = findings.filter(({ level }) => level === "error");
  if (errors.length > 0) {
    process.stderr.write(errors.map(({ text }) => text).join("\n"));
    throw new Error(`Clippy reported ${errors.length} errors`);
  }

  const counts = count_findings(findings);
  if (mode === "--report") {
    process.stdout.write(`${markdown_report(counts)}\n`);
    return;
  }
  if (mode === "--update") {
    await writeFile(baseline_path, `${JSON.stringify(counts, null, 2)}\n`);
    process.stdout.write(`Wrote ${relative(root, baseline_path)}\n`);
    return;
  }

  const baseline = JSON.parse(await readFile(baseline_path, "utf8")) as Counts;
  const changes = baseline_changes(counts, baseline);
  const raised = changes.filter(({ was, now }) => now > was);
  const lowered = changes.filter(({ was, now }) => now < was);
  const list = (entries: typeof changes): string =>
    entries.map(({ crate, lint, was, now }) => `  ${crate} ${lint}: ${was} -> ${now}`).join("\n");
  if (raised.length > 0) {
    for (const { crate, lint } of raised) {
      const places = findings.filter((finding) => finding.crate === crate && finding.lint === lint);
      process.stderr.write(places.map(({ text }) => text).join("\n"));
    }
    throw new Error(
      `Rust lint counts above ${relative(root, baseline_path)}:\n${list(raised)}\n` +
        "Fix the new warnings shown above.",
    );
  }
  if (lowered.length > 0) {
    // Pull requests leave the baseline alone so that two of them never
    // conflict in it; one `--update` after each merge batch records the
    // lower counts.
    process.stderr.write(
      `${relative(root, baseline_path)} allows more than the code has; ` +
        `\`--update\` lowers it:\n${list(lowered)}\n`,
    );
  }
}

if (import.meta.main) await main();
