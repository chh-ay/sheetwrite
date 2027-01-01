import { describe, expect, it } from "bun:test";

import { familyManifest, manifestText, type FamilyRules } from "./engine-family-manifest.js";

const CRATE = "sheetwrite_engine[0123456789abcdef]";

const RULES: FamilyRules = {
  finance: { paths: ["eval::analysis::finance::"] },
  math: { paths: ["eval::analysis::math::"] },
  lambda: { paths: ["eval::analysis::lambda::"], entries: ["lambda::evaluate_family$"] },
  array: { paths: ["eval::analysis::reshape::"], requires: ["lambda"] },
};

/** The families that the engine asks for before it calls them. */
const ASKED = new Set(Object.keys(RULES));

/** A call graph as `wasm-opt --print-call-graph` writes it. */
function call_graph(
  nodes: { exported?: string[]; defined?: string[]; table?: string[] },
  calls: [string, string][],
): string {
  return [
    "digraph call {",
    ...(nodes.exported ?? []).map((name) => `  "${name}" [style="filled", fillcolor="gray"];`),
    ...(nodes.defined ?? []).map((name) => `  "${name}" [style="filled", fillcolor="white"];`),
    ...(nodes.table ?? []).map((name) => `  "${name}" [style="filled, rounded"];`),
    ...calls.map(([caller, callee]) => `  "${caller}" -> "${callee}"; // call`),
    "}",
  ].join("\n");
}

const name = (path: string): string => `${CRATE}::${path}`;
const EXPORT = "cellstore_recompute";
const EVAL = name("eval::eval_ast");
const FINANCE_HOOK = name("eval::analysis::FAMILIES::finance_scalar::evaluate");
const MATH_HOOK = name("eval::analysis::FAMILIES::math_scalar::evaluate");
const ARRAY_HOOK = name("eval::analysis::FAMILIES::reshape_array::evaluate");
const LAMBDA_ENTRY = name("eval::analysis::lambda::evaluate_family");
const PMT = name("eval::analysis::finance::pmt");
const POW = "pow";
const SIN = "sin";
const CLOSURE_HELPER = name("eval::analysis::lambda::bind");

const GRAPH = call_graph(
  {
    exported: [EXPORT],
    defined: [EVAL, LAMBDA_ENTRY, PMT, POW, SIN, CLOSURE_HELPER],
    table: [FINANCE_HOOK, MATH_HOOK, ARRAY_HOOK],
  },
  [
    [EXPORT, EVAL],
    [EVAL, POW],
    [EVAL, LAMBDA_ENTRY],
    [FINANCE_HOOK, PMT],
    [PMT, POW],
    [PMT, SIN],
    [MATH_HOOK, SIN],
    [ARRAY_HOOK, CLOSURE_HELPER],
    [LAMBDA_ENTRY, CLOSURE_HELPER],
  ],
);

describe("familyManifest", () => {
  const manifest = familyManifest(GRAPH, RULES, ASKED);

  it("gives a family its hooks, rule entries and the code only they reach", () => {
    expect(manifest.families.get("finance")?.sort()).toEqual([FINANCE_HOOK, PMT].sort());
    expect(manifest.families.get("math")).toEqual([MATH_HOOK]);
    expect(manifest.families.get("lambda")?.sort()).toEqual([CLOSURE_HELPER, LAMBDA_ENTRY].sort());
  });

  it("keeps code the primary reaches in the primary", () => {
    const assigned = [...manifest.families.values()].flat();
    expect(assigned).not.toContain(POW);
    expect(assigned).not.toContain(EVAL);
  });

  it("gives code two families reach to the family both require", () => {
    expect(manifest.families.get("array")).toEqual([ARRAY_HOOK]);
    expect(manifest.shared.has(CLOSURE_HELPER)).toBe(false);
  });

  it("marks code unrelated families share", () => {
    expect(manifest.shared.get(SIN)?.sort()).toEqual(["finance", "math"]);
  });

  it("shares a function with the family that owns its caller", () => {
    const rules: FamilyRules = {
      math: { paths: ["eval::analysis::math::"] },
      lambda: { paths: [], entries: ["lambda::evaluate_family$"] },
      finance: { paths: ["eval::analysis::finance::"], requires: ["lambda"] },
      array: { paths: ["eval::analysis::reshape::"], requires: ["lambda"] },
    };
    const graph = call_graph(
      { defined: [LAMBDA_ENTRY, PMT, SIN], table: [FINANCE_HOOK, MATH_HOOK, ARRAY_HOOK] },
      [
        [FINANCE_HOOK, PMT],
        [ARRAY_HOOK, PMT],
        [PMT, SIN],
        [MATH_HOOK, SIN],
      ],
    );

    const { families, shared } = familyManifest(graph, rules, ASKED);
    expect(families.get("lambda")).toContain(PMT);
    expect(shared.get(SIN)?.sort()).toEqual(["lambda", "math"]);
  });

  it("writes wasm-split's manifest format", () => {
    expect(
      manifestText({
        families: new Map([["math", ["b", "a"]]]),
        shared: new Map(),
        copied: new Map(),
      }),
    ).toBe("math\na\nb\n");
  });

  it("reads crate disambiguators of fewer than 16 hex digits", () => {
    const short_crate = GRAPH.replaceAll(CRATE, "sheetwrite_engine[123456789abcdef]");
    expect(familyManifest(short_crate, RULES, ASKED).families.get("math")).toEqual([
      MATH_HOOK.replace(CRATE, "sheetwrite_engine[123456789abcdef]"),
    ]);
  });

  it("leaves a function in the primary that also has an export outside the family", () => {
    const rules: FamilyRules = { rows: { paths: [], entries: ["^rowtable_"] } };
    const graph = call_graph({ exported: ["rowtable_count", "rowtable_read"] }, []);
    const joined = ["rowtable_count", "syntaxerror_from"];
    const exports = new Map(joined.map((name) => [name, joined]));

    const { families } = familyManifest(graph, rules, new Set(["rows"]), exports);
    expect(families.get("rows")).toEqual(["rowtable_read"]);
  });

  it("copies the primary code a family's rules name into that family, and keeps the original", () => {
    const rules = { ...RULES, finance: { ...RULES.finance!, copies: ["^pow$"] } };
    const copying = familyManifest(GRAPH, rules, ASKED);
    expect(copying.copied.get(POW)).toEqual(["finance"]);
    expect([...copying.families.values()].flat()).not.toContain(POW);
  });

  it("fails when a family copies a function none of its functions calls", () => {
    const rules = { ...RULES, math: { ...RULES.math!, copies: ["^pow$"] } };
    expect(() => familyManifest(GRAPH, rules, ASKED)).toThrow("math copies ^pow$");
  });

  it("fails when the engine calls into a module that it can't ask for", () => {
    const without = (family: string): Set<string> =>
      new Set([...ASKED].filter((asked) => asked !== family));
    // The primary calls lambda's entry; array requires lambda, so that call is fine.
    expect(() => familyManifest(GRAPH, RULES, without("lambda"))).toThrow(
      "eval::eval_ast (primary) calls eval::analysis::lambda::evaluate_family in the module lambda",
    );
    // Only the table, which the host fills, leads to finance.
    expect(() => familyManifest(GRAPH, RULES, without("finance"))).not.toThrow();
  });

  it.each([
    [{ paths: ["eval::analysis::text::"] }, "text: eval::analysis::text::"],
    [{ paths: [], entries: ["^pow$", "^pwo$"] }, "text: ^pwo$"],
    // One name of two is right, also in a group within a group.
    [{ paths: [], entries: ["^(pow|pwo)$"] }, "text: ^pwo$"],
    [{ paths: [], entries: ["^(sin|p(ow|wo))$"] }, "text: ^pwo$"],
  ])("names a rule that matches no function: %j", (text, stale) => {
    expect(() => familyManifest(GRAPH, { ...RULES, text }, ASKED)).toThrow(stale);
  });
});
