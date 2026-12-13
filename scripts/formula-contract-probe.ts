import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import * as engine from "@sheetwrite/wasm";

import { analyzeFormula, listFunctions } from "../packages/core/src/functions.js";
import { initSheetwrite, SheetwriteStore } from "../packages/core/src/index.js";
import { makeWorkbook } from "../packages/core/test/fixtures.js";

// Independent closed-form values cover every optional dispatch arm, not merely registration.
const DISTRIBUTION_CASES: readonly (readonly [string, number])[] = [
  ["=NORM.DIST(0,0,1,TRUE)", 0.5],
  ["=NORM.INV(0.5,3,2)", 3],
  ["=NORM.S.DIST(0,FALSE)", 1 / Math.sqrt(2 * Math.PI)],
  ["=NORM.S.INV(0.5)", 0],
  ["=T.DIST(0,1,TRUE)", 0.5],
  ["=T.DIST.2T(1,1)", 0.5],
  ["=T.DIST.RT(1,1)", 0.25],
  ["=T.INV(0.75,1)", 1],
  ["=T.INV.2T(0.5,1)", 1],
  ["=CHISQ.DIST(2,2,TRUE)", 1 - Math.exp(-1)],
  ["=CHISQ.DIST.RT(2,2)", Math.exp(-1)],
  ["=CHISQ.INV(0.5,2)", 2 * Math.LN2],
  ["=CHISQ.INV.RT(0.5,2)", 2 * Math.LN2],
  ["=F.DIST(1,2,2,TRUE)", 0.5],
  ["=F.DIST.RT(1,2,2)", 0.5],
  ["=F.INV(0.5,2,2)", 1],
  ["=F.INV.RT(0.5,2,2)", 1],
  ["=BINOM.DIST(2,4,0.5,FALSE)", 0.375],
  ["=POISSON.DIST(0,2,FALSE)", Math.exp(-2)],
  ["=EXPON.DIST(1,2,TRUE)", 1 - Math.exp(-2)],
  ["=GAMMA(5)", 24],
  ["=GAMMALN(5)", Math.log(24)],
  ["=GAMMA.DIST(2,1,2,TRUE)", 1 - Math.exp(-1)],
  ["=GAMMA.INV(0.5,1,2)", 2 * Math.LN2],
  ["=BETA.DIST(3,1,1,TRUE,2,4)", 0.5],
  ["=BETA.INV(0.5,1,1,2,4)", 3],
  ["=LOGNORM.DIST(1,0,1,TRUE)", 0.5],
  ["=LOGNORM.INV(0.5,0,1)", 1],
  ["=WEIBULL.DIST(2,1,2,TRUE)", 1 - Math.exp(-1)],
  ["=CONFIDENCE.NORM(0.31731050786291415,2,4)", 1],
  ["=CONFIDENCE.T(0.5,1,2)", 1 / Math.sqrt(2)],
  ["=STANDARDIZE(5,3,2)", 1],
  ["=FISHER(0.5)", Math.log(3) / 2],
  ["=FISHERINV(0)", 0],
  ["=PHI(0)", 1 / Math.sqrt(2 * Math.PI)],
  ["=GAUSS(0)", 0],
];
const DOMAIN_ERRORS = ["=NORM.INV(0,0,1)", "=GAMMA.DIST(1,0,1,TRUE)", "=BETA.INV(-1,1,1)"];
const NUMERICAL_TOLERANCE = 1e-8;

// Concurrent initialization is shared, and Node loads every engine family with the engine.
await Promise.all([initSheetwrite(), initSheetwrite()]);
assert.equal(engine.isLoaded(), true, "the engine must be loaded");
for (const family of engine.FAMILY_NAMES) {
  assert.equal(engine.families.isResident(family), true, `${family} must be resident in Node`);
}
const inventory = JSON.parse(
  readFileSync(
    new URL("../test/conformance/formula-contract.inventory.json", import.meta.url),
    "utf8",
  ),
) as { functions: Array<{ canonical: string; aliases: string[] }> };
assert.deepEqual(
  engine.functionNames(),
  inventory.functions.flatMap((formula) => [formula.canonical, ...formula.aliases]).sort(),
  "engine names must match the contract including aliases",
);

const store = new SheetwriteStore(
  makeWorkbook(DISTRIBUTION_CASES.length + DOMAIN_ERRORS.length + 1),
);
try {
  const sources = [...DISTRIBUTION_CASES.map(([source]) => source), ...DOMAIN_ERRORS, "=SUM(1,2)"];
  store.applyTransaction({
    patches: sources.map((source, row) => ({
      op: "set" as const,
      addr: { sheet: "s1", row, col: 1 },
      value: { kind: "formula" as const, src: source },
    })),
  });
  for (const [row, [source, expected]] of DISTRIBUTION_CASES.entries()) {
    const address = { sheet: "s1", row, col: 1 };
    assert.equal(store.getFormula(address), source, "evaluation must preserve formula source");
    const actual = store.getCell(address).resolved;
    assert.equal(typeof actual, "number", source);
    assert.ok(
      typeof actual === "number" &&
        Number.isFinite(actual) &&
        Math.abs(actual - expected) <= NUMERICAL_TOLERANCE,
      `${source}: expected ${expected}, got ${actual}`,
    );
  }
  for (const [offset, source] of DOMAIN_ERRORS.entries()) {
    assert.equal(
      store.getCell({ sheet: "s1", row: DISTRIBUTION_CASES.length + offset, col: 1 }).resolved,
      "#NUM!",
      source,
    );
  }
  assert.equal(
    store.getCell({ sheet: "s1", row: sources.length - 1, col: 1 }).resolved,
    3,
    "base functions must evaluate",
  );

  // Formula help completes names from this analysis of the store's function list. Its ranking
  // belongs to formula help's own tests; this contract checks which names the engine offers.
  const completion = analyzeFormula("=NORM.", 6, await listFunctions(store)).completion;
  assert.deepEqual(
    (completion?.matches.map((fn) => fn.name) ?? []).sort(),
    ["NORM.DIST", "NORM.INV", "NORM.S.DIST", "NORM.S.INV"],
    "autocomplete must list the engine's distribution names",
  );
} finally {
  store.dispose();
}
process.stdout.write("distribution evaluation and assist contract passed\n");
