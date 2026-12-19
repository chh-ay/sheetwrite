import { describe, expect, it } from "bun:test";
import { readdir, readFile } from "node:fs/promises";
import { dirname, join, relative, resolve } from "node:path";

import { requiresDocumentationBuild, requiresRustTests } from "./ci-paths.js";

const ROOT = resolve(import.meta.dir, "..");

/** A file the crates compile in: `include_str!("…")` beside the source, or under the crate. */
const INCLUDE =
  /include_(?:str|bytes)!\(\s*(?:concat!\(\s*env!\("CARGO_MANIFEST_DIR"\),\s*)?"([^"]+)"/gu;

async function included_paths(): Promise<string[]> {
  const included: string[] = [];
  for (const crate of await readdir(join(ROOT, "crates"))) {
    const crate_root = join(ROOT, "crates", crate);
    const sources = await readdir(crate_root, { recursive: true });
    const rust_sources = sources.filter(
      (path) => path.endsWith(".rs") && !path.startsWith("target/"),
    );
    for (const source of rust_sources) {
      const source_path = join(crate_root, source);
      const text = await readFile(source_path, "utf8");
      for (const match of text.matchAll(INCLUDE)) {
        const target = match[1] ?? "";
        const from = target.startsWith("/") ? crate_root : dirname(source_path);
        included.push(relative(ROOT, join(from, target)).replaceAll("\\", "/"));
      }
    }
  }
  return included;
}

describe("documentation CI path classification", () => {
  it("takes the expensive lane for mixed, unknown, and empty change sets", () => {
    expect(requiresDocumentationBuild(["README.md", "docs/src/router.tsx"])).toBeTrue();
    expect(requiresDocumentationBuild(["new-subsystem/config.json"])).toBeTrue();
    expect(requiresDocumentationBuild([])).toBeTrue();
  });

  it("skips the documentation build for Rust integration test changes only", () => {
    expect(
      requiresDocumentationBuild([
        "crates/engine/tests/allocation.rs",
        "crates/queries/tests/execution.rs",
      ]),
    ).toBeFalse();
    expect(requiresDocumentationBuild(["crates/engine/src/tests/formulas_e2e.rs"])).toBeTrue();
  });
});

describe("Rust CI path classification", () => {
  it("skips the Rust tests only for paths outside the crates and their job", () => {
    expect(
      requiresRustTests(["docs/src/router.tsx", "packages/core/src/grid.ts", "README.md"]),
    ).toBeFalse();
    expect(requiresRustTests(["docs/src/router.tsx", "crates/engine/src/lib.rs"])).toBeTrue();
    expect(requiresRustTests(["scripts/coverage.ts"])).toBeTrue();
    expect(requiresRustTests(["Cargo.lock"])).toBeTrue();
    expect(requiresRustTests(["new-subsystem/config.json"])).toBeTrue();
    expect(requiresRustTests([])).toBeTrue();
  });

  it("runs the Rust tests for every file outside the crates that they compile in", async () => {
    const included = (await included_paths()).filter((path) => !path.startsWith("crates/"));

    expect(included).toContain("packages/xlsx/src/model/dax-functions.ts");
    for (const path of included) expect([path, requiresRustTests([path])]).toEqual([path, true]);
  });
});
