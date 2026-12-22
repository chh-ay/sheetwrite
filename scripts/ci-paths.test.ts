import { describe, expect, it } from "bun:test";
import { readdir, readFile } from "node:fs/promises";
import { dirname, join, relative, resolve } from "node:path";

import {
  type CargoPackage,
  jobGroups,
  jobOutputs,
  linkedCrates,
  lockedForWasm,
  type RustLinks,
} from "./ci-paths.js";

const ROOT = resolve(import.meta.dir, "..");
const LINKS: RustLinks = {
  crates: new Set(["base", "engine", "wasm", "document", "xlsx"]),
  linked: new Set(["base", "engine", "wasm"]),
  lock_reaches_wasm: false,
};
const RUST_ONLY = ["rust"];

const picked = (paths: readonly string[], links: Partial<RustLinks> = {}): string[] =>
  [...jobGroups(paths, { ...LINKS, ...links })].sort();
const everything = picked([]);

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

describe("the jobs a change needs", () => {
  it("runs everything for a path no rule knows, alone or beside known ones", () => {
    for (const paths of [
      [],
      ["new-subsystem/config.json"],
      ["crates/new-crate/src/lib.rs"],
      ["crates/xlsx/src/lib.rs", "Cargo.toml"],
      [".changeset/fix.md", ".github/workflows/ci.yml"],
      ["scripts/workspace-tooling.ts"],
    ])
      expect([paths, picked(paths)]).toEqual([paths, everything]);
  });

  it("runs only the Rust tests for a crate no package contains", () => {
    expect(picked(["crates/xlsx/src/sheet.rs", "crates/document/src/lib.rs"])).toEqual(RUST_ONLY);
    expect(picked(["crates/xlsx/src/sheet.rs", "Cargo.lock"])).toEqual(RUST_ONLY);
  });

  it("runs everything once the WASM links the crate, or a locked dependency of it changed", () => {
    const linked = new Set([...LINKS.linked, "document"]);

    expect(picked(["crates/document/src/lib.rs"], { linked })).toContain("unit");
    expect(picked(["Cargo.lock"], { lock_reaches_wasm: true })).toEqual(everything);
  });

  it("runs the Rust tests for every file outside the crates that they compile in", async () => {
    const included = (await included_paths()).filter((path) => !path.startsWith("crates/"));

    expect(included).toContain("packages/xlsx/src/model/dax-functions.ts");
    for (const path of included) expect([path, requiresRustTests([path])]).toEqual([path, true]);
  });
});
