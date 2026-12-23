import { expect, it } from "bun:test";

import { CellStore, load } from "../loader-node.mjs";

await load();

/** The value of `formula` with `name` defined as `source`, and whether the engine still works. */
function evaluate(name: string, source: string, formula: string): (string | number | undefined)[] {
  const store = new CellStore();
  const sheet = store.addSheet(2, 2);
  store.setNumber(sheet, 0, 1, 1, 0);
  store.setNames([name, source], Int32Array.of(-1, -1, 0, 0, 0, 0));
  store.setFormula(sheet, 0, 0, formula, 0);
  store.setFormula(sheet, 1, 0, "=1+1", 0);
  store.recompute(sheet);
  const values = [0, 1].map((row) => {
    const cell = store.getCell(sheet, row, 0);
    const value = cell.string ?? cell.num;
    cell.free();
    return value;
  });
  store.free();
  return values;
}

it("recurses hundreds of LAMBDA calls deep, and returns #NUM! past the limit", () => {
  const depth = "=LAMBDA(n,IF(n=0,0,1+DEPTH(n-1)))";
  expect(evaluate("DEPTH", depth, "=DEPTH(200)")).toEqual([200, 2]);
  // Excel's limit for one parameter is 5,460 calls.
  expect(evaluate("DEPTH", depth, "=DEPTH(5461)")).toEqual(["#NUM!", 2]);
});

it("calculates operator chains as long as a formula may be", () => {
  // Excel allows 8,192 characters, and these are the values it shows.
  for (const [formula, value] of [
    [`=${Array(4096).fill("1").join("+")}`, 4096],
    [`=${Array(4096).fill("1").join("^")}`, 1],
    [`=${Array(2730).fill("B1").join("&")}`, "1".repeat(2730)],
    [`=SUM(${Array(1365).fill("B1:B2").join("+")})`, 1365],
    [`=1${"%".repeat(8190)}`, 0],
    [`=${"-".repeat(1000)}1`, 1],
  ] as const) {
    expect(evaluate("ONE", "=1", formula)).toEqual([value, 2]);
  }
});

it("returns #NUM! where a recursion would overflow a family's stack", () => {
  // Each call nests eight VSTACK and HSTACK calls, whose family has a 64 KiB stack of its
  // own: without the check, about 30 calls fill it.
  const stacks = `=LAMBDA(n,IF(n=0,0,1+SUM(${"VSTACK(HSTACK(".repeat(4)}DA(n-1)${"))".repeat(4)})))`;
  expect(evaluate("DA", stacks, "=DA(20)")).toEqual([20, 2]);
  expect(evaluate("DA", stacks, "=DA(5000)")).toEqual(["#NUM!", 2]);
});

it("returns #NUM! where a recursion would overflow the engine's stack", () => {
  // Each call nests 60 SUMs, whose frames fill the engine's stack before any level limit.
  const sums = `=LAMBDA(n,IF(n=0,0,${"SUM(".repeat(60)}DS(n-1)${")".repeat(60)}+1))`;
  expect(evaluate("DS", sums, "=DS(5000)")).toEqual(["#NUM!", 2]);
});
