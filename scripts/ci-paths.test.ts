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

  it("samples the browser tests for the engine, and runs all jobs for its exports", () => {
    expect(picked(["crates/engine/src/lib.rs"])).toEqual([
      "browser-sample",
      "rust",
      "size",
      "unit",
    ]);
    expect(picked(["crates/wasm/src/lib.rs"])).toEqual(everything);
  });

  it("adds up the jobs of all paths", () => {
    const both = picked(["crates/engine/src/lib.rs", "docs/src/router.tsx"]);

    expect(both).toContain("rust");
    expect(both).toContain("browser");
    expect(both).toContain("sweep");
    expect(both).not.toContain("consumers");
  });

  it("runs the Rust tests for every file outside the crates that they compile in", async () => {
    const included = (await included_paths()).filter((path) => !path.startsWith("crates/"));

    expect(included).toContain("packages/xlsx/src/model/dax-functions.ts");
    for (const path of included)
      expect([path, picked([path]).includes("rust")]).toEqual([path, true]);
  });
});

describe("the outputs", () => {
  it("builds what the picked jobs open", () => {
    expect(jobOutputs(new Set(["rust"]))).toMatchObject({ artifacts: "false", docs: "false" });
    expect(jobOutputs(new Set(["unit"]))).toMatchObject({ artifacts: "true", docs: "false" });
    expect(jobOutputs(new Set(["sweep"]))).toMatchObject({ artifacts: "true", docs: "true" });
  });

  it("names one shard for the sample and every shard for the whole suite", () => {
    expect(jobOutputs(new Set(["browser-sample"]))).toMatchObject({
      browser: "true",
      browser_shards: "[1]",
      docs: "true",
    });
    expect(jobOutputs(new Set(["browser-sample", "browser"]))).toMatchObject({
      browser_shards: "[1,2,3,4,5,6]",
      browser_total: "6",
    });
  });
});

describe("what the WASM links", () => {
  const crate = (folder: string, dependencies: CargoPackage["dependencies"]): CargoPackage => ({
    name: `sheetwrite-${folder}`,
    manifest_path: `/repo/crates/${folder}/Cargo.toml`,
    dependencies,
  });
  const on = (folder: string, kind: string | null = null) => ({
    name: `sheetwrite-${folder}`,
    kind,
  });

  it("follows normal and build dependencies, not those of tests", () => {
    const { linked, crates } = linkedCrates([
      crate("wasm", [on("engine"), on("tables", "build"), { name: "serde", kind: null }]),
      crate("engine", [on("base"), on("xlsx", "dev")]),
      crate("base", []),
      crate("tables", []),
      crate("xlsx", [on("base")]),
    ]);

    expect([...linked].sort()).toEqual(["base", "engine", "tables", "wasm"]);
    expect(crates.has("xlsx")).toBeTrue();
  });

  it("sees a changed package in Cargo.lock only where the WASM reaches it", () => {
    const lock = (serde: string, zip: string) => `
[[package]]
name = "sheetwrite-wasm"
version = "0.0.0"
dependencies = ["serde"]

[[package]]
name = "sheetwrite-xlsx"
version = "0.0.0"
dependencies = ["zip"]

[[package]]
name = "serde"
version = "${serde}"

[[package]]
name = "zip"
version = "${zip}"
`;

    expect(lockedForWasm(lock("1.0.0", "2.0.0"))).toBe(lockedForWasm(lock("1.0.0", "3.0.0")));
    expect(lockedForWasm(lock("1.0.0", "2.0.0"))).not.toBe(lockedForWasm(lock("1.0.1", "2.0.0")));
  });
});
