import { describe, expect, it } from "bun:test";
import { readdir, readFile } from "node:fs/promises";
import { dirname, join, relative, resolve } from "node:path";

import {
  type CargoPackage,
  jobGroups,
  jobOutputs,
  lockedForWasm,
  modulesOfCrates,
  type RustLinks,
  wasmModules,
} from "./ci-paths.js";

const ROOT = resolve(import.meta.dir, "..");

const crate = (
  folder: string,
  dependencies: CargoPackage["dependencies"],
  crate_type = "lib",
): CargoPackage => ({
  name: `sheetwrite-${folder}`,
  manifest_path: `/repo/crates/${folder}/Cargo.toml`,
  dependencies,
  targets: [{ crate_types: [crate_type, "rlib"] }, { crate_types: ["bin"] }],
});
const on = (folder: string, kind: string | null = null) => ({ name: `sheetwrite-${folder}`, kind });

/** The workspace's shape: three WASM modules, and one crate in none of them. */
const CRATES = [
  crate("wasm", [on("engine"), on("base"), { name: "serde", kind: null }], "cdylib"),
  crate("wasm-history", [on("history"), on("document"), on("base")], "cdylib"),
  crate("wasm-queries", [on("queries"), on("document"), on("base")], "cdylib"),
  crate("history", [on("base"), on("document")]),
  crate("queries", [on("base"), on("document")]),
  crate("engine", [on("base"), on("tables", "build"), on("xlsx", "dev")]),
  crate("tables", []),
  crate("base", []),
  crate("document", [on("base")]),
  crate("xlsx", [on("base"), on("document")]),
];
const LINKS: RustLinks = { modules_of: modulesOfCrates(CRATES), lock_reaches_wasm: false };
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
    expect(picked(["crates/xlsx/src/sheet.rs"])).toEqual(RUST_ONLY);
    expect(picked(["crates/xlsx/src/sheet.rs", "Cargo.lock"])).toEqual(RUST_ONLY);
  });

  it("runs the package's tests and every browser shard for a crate in a WASM module of its own", () => {
    const jobs = ["browser", "rust", "size", "unit"];

    expect(picked(["crates/history/src/lib.rs"])).toEqual(jobs);
    expect(picked(["crates/wasm-history/src/lib.rs"])).toEqual(jobs);
    expect(picked(["crates/document/src/lib.rs"])).toEqual(jobs);
    expect(picked(["crates/queries/src/lib.rs"])).toEqual(jobs);
    expect(picked(["crates/wasm-queries/src/lib.rs"])).toEqual(jobs);
    expect(picked(["crates/base/src/lib.rs"])).toEqual(jobs);
  });

  it("counts a crate as published once it becomes a WASM module, with all it links", () => {
    const with_shapes = [...CRATES, crate("shapes", [])];
    const with_xlsx = with_shapes.map((found) =>
      found.name === "sheetwrite-xlsx"
        ? crate("xlsx", [...found.dependencies, on("shapes")], "cdylib")
        : found,
    );
    const paths = ["crates/xlsx/src/lib.rs", "crates/shapes/src/lib.rs"];

    expect(picked(paths, { modules_of: modulesOfCrates(with_shapes) })).toEqual(RUST_ONLY);
    for (const path of paths)
      expect([path, picked([path], { modules_of: modulesOfCrates(with_xlsx) })]).toEqual([
        path,
        ["browser", "rust", "size", "unit"],
      ]);
  });

  it("runs everything when a locked dependency of a WASM module changed", () => {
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

  it("adds nothing but the unit jobs for the scripts and settings only developers use", () => {
    const engine = picked(["crates/engine/src/lib.rs"]);
    const beside = ["scripts/export-calls.ts", "scripts/README.md", ".knip.json", ".typos.toml"];

    expect(picked(["crates/engine/src/lib.rs", ...beside])).toEqual(engine);
    expect(picked(beside)).toEqual(["unit"]);
  });

  it("adds up the jobs of all paths", () => {
    const both = picked(["crates/engine/src/lib.rs", "docs/src/router.tsx"]);

    expect(both).toContain("rust");
    expect(both).toContain("browser");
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
    expect(jobOutputs(new Set(["browser"]))).toMatchObject({ artifacts: "true", docs: "true" });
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

describe("what the published WASM modules contain", () => {
  it("follows normal and build dependencies, not those of tests", () => {
    expect(LINKS.modules_of.get("tables")).toEqual(["sheetwrite-wasm"]);
    expect(LINKS.modules_of.get("xlsx")).toEqual([]);
    expect(LINKS.modules_of.get("base")).toEqual([
      "sheetwrite-wasm",
      "sheetwrite-wasm-history",
      "sheetwrite-wasm-queries",
    ]);
  });

  it("knows every crate that a package's build compiles as a WASM module", async () => {
    const built = new Set<string>();
    for (const folder of await readdir(join(ROOT, "packages"))) {
      const manifest = await readFile(join(ROOT, "packages", folder, "package.json"), "utf8");
      for (const [, name = ""] of manifest.matchAll(/\.\.\/\.\.\/crates\/([\w-]+)/gu))
        built.add(name);
    }

    expect([...built].sort()).toEqual(["wasm", "wasm-history", "wasm-queries"]);
    for (const name of built) {
      const { lib } = Bun.TOML.parse(
        await readFile(join(ROOT, "crates", name, "Cargo.toml"), "utf8"),
      ) as { lib?: { "crate-type"?: string[] } };
      const found = { ...crate(name, []), targets: [{ crate_types: lib?.["crate-type"] ?? [] }] };

      expect(wasmModules([...CRATES.slice(0, 1), found])).toContain(`sheetwrite-${name}`);
    }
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

    const locked = (serde: string, zip: string, modules = ["sheetwrite-wasm"]) =>
      lockedForWasm(lock(serde, zip), modules);

    expect(locked("1.0.0", "2.0.0")).toBe(locked("1.0.0", "3.0.0"));
    expect(locked("1.0.0", "2.0.0")).not.toBe(locked("1.0.1", "2.0.0"));

    const both = ["sheetwrite-wasm", "sheetwrite-xlsx"];
    expect(locked("1.0.0", "2.0.0", both)).not.toBe(locked("1.0.0", "3.0.0", both));
  });
});
