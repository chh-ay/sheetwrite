const DOCUMENTATION_INDEPENDENT_PATHS = [
  /^\.changeset\//,
  /^\.github\/ISSUE_TEMPLATE\//,
  /^\.github\/(?:CODEOWNERS|dependabot\.yml)$/,
  /^(?:CONTRIBUTING|LICENSE|SECURITY|SUPPORT)\.md$/,
  /^packages\/[^/]+\/(?:test|tests)\//,
  // Rust integration tests. Test modules under `src/` stay: the compatibility page names them.
  /^crates\/[^/]+\/tests\//,
  /^bench\/test\//,
  /^scripts\/[^/]+\.test\.ts$/,
  /^test\/(?!browser\/)/,
] as const;

/**
 * Paths that neither the Rust crates nor the Rust Tests & Coverage job read. The
 * crates read two files outside `crates/` (ci-paths.test.ts holds every
 * `include_str!` to this list): the DAX function list in the xlsx package and
 * the number fixtures under `test/fixtures/`. The job's scripts, Cargo and Bun
 * settings, and workflows stay outside the list.
 */
const RUST_INDEPENDENT_PATHS = [
  /^\.changeset\//,
  /^\.github\/ISSUE_TEMPLATE\//,
  /^\.github\/(?:CODEOWNERS|dependabot\.yml)$/,
  /^(?:CHANGELOG|CONTRIBUTING|GLOSSARY|LICENSE|README|SECURITY|SUPPORT)\.md$/,
  /^bench\//,
  /^docs\//,
  /^packages\/(?!xlsx\/src\/model\/dax-functions\.ts$)/,
  /^test\/(?!fixtures\/)/,
] as const;

function every_path_independent(
  paths: readonly string[],
  independent: readonly RegExp[],
): boolean {
  if (paths.length === 0) return false;
  return paths.every((path) => independent.some((pattern) => pattern.test(path)));
}

/**
 * Returns true unless every changed path is proven independent from the generated
 * documentation, public APIs, examples, package outputs, and browser contracts.
 * Unknown paths deliberately take the expensive lane.
 */
export function requiresDocumentationBuild(paths: readonly string[]): boolean {
  return !every_path_independent(paths, DOCUMENTATION_INDEPENDENT_PATHS);
}

/**
 * Returns true unless every changed path is proven independent from the Rust
 * crates and their test job. Unknown and empty change sets run the tests.
 */
export function requiresRustTests(paths: readonly string[]): boolean {
  return !every_path_independent(paths, RUST_INDEPENDENT_PATHS);
}

function changed_paths(base_sha: string): readonly string[] {
  if (!/^[0-9a-f]{40}$/.test(base_sha)) {
    throw new Error("BASE_SHA must be a full lowercase commit SHA");
  }
  if (/^0+$/.test(base_sha)) return [];

  const result = Bun.spawnSync(
    ["git", "diff", "--name-only", "--diff-filter=ACDMRTUXB", base_sha, "HEAD"],
    { stderr: "pipe", stdout: "pipe" },
  );
  if (result.exitCode !== 0) {
    throw new Error(`git diff failed: ${result.stderr.toString().trim()}`);
  }
  return result.stdout
    .toString()
    .split("\n")
    .map((path) => path.trim())
    .filter(Boolean);
}

if (import.meta.main) {
  const base_sha = process.env.BASE_SHA;
  if (!base_sha) throw new Error("BASE_SHA is required");
  const paths = changed_paths(base_sha);
  console.log(`docs_required=${requiresDocumentationBuild(paths)}`);
  console.log(`rust_required=${requiresRustTests(paths)}`);
}
