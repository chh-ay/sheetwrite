import { describe, expect, it } from "bun:test";

import {
  type CargoMetadata,
  crateDependencyIssues,
  moduleCycleIssues,
  moduleCycles,
} from "./check-crate-dependencies.js";
import { countJavaScriptThrows, readCrateModules } from "./rust-modules.js";

// The live crates are checked by `bun run lint:rust`; these cases prove that the check
// reports what it enforces and reads Rust as the compiler does.

const crate = (files: Record<string, string>) =>
  readCrateModules("src/lib.rs", (file) => files[file]);

/** The edges found in `alpha.rs`, for a crate with the modules alpha, beta and gamma. */
const alpha_uses = (source: string, root = ""): string[] =>
  crate({
    "src/lib.rs": `mod alpha;\nmod beta;\nmod gamma;\n${root}`,
    "src/alpha.rs": source,
    "src/beta.rs": "",
    "src/gamma.rs": "",
  }).uses.map(({ to, line }) => `${to}:${line}`);

describe("readCrateModules", () => {
  it.each([
    [
      "a nested use",
      "use crate::{\n  beta::{Left, Right},\n  gamma as other,\n};",
      ["beta:2", "beta:2", "gamma:3"],
    ],
    [
      "a path in code",
      "fn run() -> u32 {\n  crate::beta::run(super::gamma::SIZE)\n}",
      ["beta:2", "gamma:2"],
    ],
    [
      "code after a word that JavaScript objects have",
      "#[wasm(constructor)]\nfn run() { crate::beta::run() }",
      ["beta:2"],
    ],
    [
      "code after a test-only const function",
      "#[cfg(test)]\nconst fn probe() {}\nuse crate::beta;",
      ["beta:3"],
    ],
    [
      "code for tests or a target",
      '#[cfg(any(test, target_arch = "wasm32"))]\nuse crate::beta;',
      ["beta:2"],
    ],
    [
      "code between lifetimes and characters",
      "fn pick<'a>(x: &'a str) { x.find('\"'); crate::beta::run('\\''); }",
      ["beta:1"],
    ],
  ])("finds %s", (_, source, uses) => {
    expect(alpha_uses(source)).toEqual(uses);
  });

  it("follows an item that the crate root re-exports to its module", () => {
    expect(alpha_uses("use crate::Store;", "pub use beta::Store;")).toEqual(["beta:1"]);
  });

  it.each([
    ["comments", "// crate::beta::run\n/* outer /* crate::beta */ crate::gamma::run */"],
    ["strings", 'const A: &str = "crate::beta::run";\nconst B: &str = r#"" crate::gamma::run"#;'],
    ["test modules", "#[cfg(test)]\nmod tests {\n  use crate::beta;\n}"],
    [
      "test functions and fields",
      "#[cfg(all(test, unix))]\nfn probe<A, B>() { crate::beta::run() }\nstruct Run {\n  #[cfg(test)]\n  probe: crate::gamma::Probe,\n}",
    ],
    ["visibility", "pub(in crate::beta) fn run() {}"],
    [
      "other crates and the module itself",
      "use std::fmt;\nuse crate::alpha::run;\nuse self::part::Part;",
    ],
  ])("leaves out %s", (_, source) => {
    expect(alpha_uses(source)).toEqual([]);
  });

  it("reads child files, inline modules and `super` from the module they stand in", () => {
    const { uses } = crate({
      "src/lib.rs": "mod alpha;\nmod beta;",
      "src/alpha/mod.rs": "mod child;\nmod inline { use super::super::beta::Inline; }",
      "src/alpha/child.rs": "use super::super::beta::Child;\nuse super::sibling;",
      "src/beta.rs": "",
    });
    expect(uses.map(({ file, path }) => `${file} ${path}`)).toEqual([
      "src/alpha/child.rs super::super::beta::Child",
      "src/alpha/mod.rs super::super::beta::Inline",
    ]);
  });

  it("counts each part of a folder for itself, also when its name comes from the folder", () => {
    const { modules, uses } = crate({
      "src/lib.rs": "mod plain;\npub mod folder;",
      "src/plain.rs": "use crate::folder::Low;\nuse crate::folder::high::High;",
      "src/folder.rs": "pub(crate) mod high;\npub(crate) mod low;\nmod own;\npub use low::Low;",
      "src/folder/high.rs": "use crate::folder::low::Low;",
      "src/folder/low.rs": "",
      "src/folder/own.rs": "use crate::plain::Plain;",
    });

    expect(modules).toEqual(["plain", "folder", "folder::high", "folder::low"]);
    expect(uses.map(({ from, to }) => `${from} > ${to}`)).toEqual([
      "plain > folder::low",
      "plain > folder::high",
      "folder::high > folder::low",
      "folder > plain",
    ]);
  });

  it("refuses a use of everything the crate root names, which hides the module", () => {
    expect(() => alpha_uses("use crate::*;")).toThrow("src/alpha.rs:1");
  });
});

describe("countJavaScriptThrows", () => {
  it.each([
    ["a call by its path", "wasm_bindgen::throw_str(&error)", 1],
    ["an import under another name", "use wasm_bindgen::throw_val as fail;", 1],
    ["methods", "first.unwrap_throw() + second.expect_throw(TEXT)", 2],
    ["a comment and a string", '// throw_str\nlet name = "throw_str";', 0],
    ["a returned error", "result.map_err(JsError::new)", 0],
  ])("counts %s", (_, source, count) => {
    expect(countJavaScriptThrows(source)).toBe(count);
  });
});

describe("moduleCycleIssues", () => {
  /** Modules a to d, where each pair in `edges` is a use, such as `ab`. */
  const modules = (...edges: string[]) =>
    crate({
      "src/lib.rs": "mod a;\nmod b;\nmod c;\nmod d;",
      ...Object.fromEntries(
        ["a", "b", "c", "d"].map((name) => [
          `src/${name}.rs`,
          edges
            .filter((edge) => edge.startsWith(name))
            .map((edge) => `use crate::${edge[1]}::Item;`)
            .join("\n"),
        ]),
      ),
    });

  it("names the module that joined a cycle and the lines that close it", () => {
    const grown = modules("ab", "ba", "bc", "ca");
    expect(moduleCycles(grown)).toEqual([{ a: ["b"], b: ["a", "c"], c: ["a"] }]);
    expect(moduleCycleIssues(grown, moduleCycles(modules("ab", "ba")))).toEqual([
      [
        "module c joined a dependency cycle of 3 modules:",
        "    c uses a: src/c.rs:1 `crate::a::Item`",
        "    a uses b: src/a.rs:1 `crate::b::Item`",
        "    b uses c: src/b.rs:2 `crate::c::Item`",
      ].join("\n"),
    ]);
  });

  it("reports two listed cycles that became one", () => {
    const listed = moduleCycles(modules("ab", "ba", "cd", "dc"));
    expect(listed).toHaveLength(2);
    const joined = modules("ab", "ba", "cd", "dc", "bc", "ca");
    expect(moduleCycleIssues(joined, listed)).toHaveLength(2);
  });

  it("names a new use between two modules of a listed cycle", () => {
    const listed = moduleCycles(modules("ab", "bc", "ca"));
    expect(moduleCycleIssues(modules("ab", "bc", "ca", "ac"), listed)).toEqual([
      [
        "module a now also uses c, in a dependency cycle of 3 modules:",
        "    a uses c: src/a.rs:2 `crate::c::Item`",
      ].join("\n"),
    ]);
  });

  it("accepts a listed cycle, a smaller one, and uses that lead nowhere back", () => {
    const listed = moduleCycles(modules("ab", "ba", "bc", "ca"));
    expect(moduleCycleIssues(modules("ab", "ba", "bc", "ca", "ad"), listed)).toEqual([]);
    expect(moduleCycleIssues(modules("ab", "ba", "bc"), listed)).toEqual([]);
  });
});

describe("crateDependencyIssues", () => {
  /** A workspace where each crate has the given normal and test dependencies. */
  const workspace = (
    crates: Record<string, { uses?: string[]; tests?: string[] }>,
    others: Record<string, string[]> = {},
  ): CargoMetadata => ({
    packages: [...Object.keys(crates), ...Object.keys(others)].map((name) => ({
      id: name,
      name,
      manifest_path:
        name in crates ? `/work/crates/${name}/Cargo.toml` : `/registry/${name}/Cargo.toml`,
      targets: [],
    })),
    workspace_members: Object.keys(crates),
    resolve: {
      nodes: [
        ...Object.entries(crates).map(([id, { uses = [], tests = [] }]) => ({
          id,
          deps: [
            ...uses.map((pkg) => ({ pkg, dep_kinds: [{ kind: null }] })),
            ...tests.map((pkg) => ({ pkg, dep_kinds: [{ kind: "dev" }] })),
          ],
        })),
        ...Object.entries(others).map(([id, uses]) => ({
          id,
          deps: uses.map((pkg) => ({ pkg, dep_kinds: [{ kind: null }] })),
        })),
      ],
    },
  });
  const plain = { dependsOn: [], usesJavaScript: false };

  it("reports a dependency that the rules don't allow, tests left out", () => {
    const metadata = workspace({
      base: {},
      engine: { uses: ["base"] },
      xlsx: { tests: ["engine"] },
    });
    expect(crateDependencyIssues(metadata, { base: plain, engine: plain, xlsx: plain })).toEqual([
      expect.stringContaining("crates/engine/Cargo.toml depends on crates/base"),
    ]);
  });

  it("reports JavaScript that comes in through another package, but not through a crate", () => {
    const metadata = workspace(
      { engine: { uses: ["clock"] }, wasm: { uses: ["wasm-bindgen"] }, tool: { uses: ["wasm"] } },
      { clock: ["js-sys"], "js-sys": [], "wasm-bindgen": [] },
    );
    const rules = {
      engine: plain,
      wasm: { dependsOn: [], usesJavaScript: true },
      tool: { dependsOn: ["wasm"], usesJavaScript: false },
    };
    expect(crateDependencyIssues(metadata, rules)).toEqual([
      expect.stringContaining(
        "crates/engine/Cargo.toml depends on JavaScript through clock -> js-sys",
      ),
    ]);
  });

  it("reports a crate without rules, and rules that no longer hold", () => {
    const issues = crateDependencyIssues(workspace({ engine: {}, extra: {} }), {
      engine: { dependsOn: ["base"], usesJavaScript: true },
      base: plain,
    });
    expect(issues).toEqual([
      expect.stringContaining("crates/engine no longer depends on base"),
      expect.stringContaining("crates/engine no longer uses JavaScript"),
      expect.stringContaining("crates/extra has no row"),
      expect.stringContaining("crates/base is gone"),
    ]);
  });
});
