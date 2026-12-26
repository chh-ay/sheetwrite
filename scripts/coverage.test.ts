import { expect, it } from "bun:test";

import { belowFloor, mergeRuns, parseLcov, withoutInlineTests } from "./coverage.js";

const ROOT = "/repo";
const GRID = "SF:packages/core/src/grid.ts";

it("adds the lines of two runs and keeps the run that reached more functions", () => {
  const first = parseLcov(`${GRID}\nFNF:3\nFNH:1\nDA:10,2\nDA:11,0\nend_of_record`, ROOT);
  const second = parseLcov(`${GRID}\nFNF:4\nFNH:2\nDA:10,0\nDA:11,3\nDA:12,0\nend_of_record`, ROOT);
  expect(mergeRuns([first, second])).toEqual([
    {
      path: "packages/core/src/grid.ts",
      lines: new Map([
        [10, 2],
        [11, 3],
        [12, 0],
      ]),
      functions: { covered: 2, total: 4 },
    },
  ]);
});

it("passes at the floor and fails one line below it, over all files together", () => {
  const files = parseLcov(
    `SF:a.ts\nFNF:1\nFNH:1\nDA:1,1\nend_of_record\nSF:b.ts\nFNF:1\nFNH:1\nDA:1,0\nend_of_record`,
    ROOT,
  );
  expect(belowFloor(files, { lines: 50, functions: 100 })).toEqual([]);
  expect(belowFloor(files, { lines: 51 })).toEqual([
    "lines coverage 50.00% is below the 51% floor",
  ]);
});

it("leaves the tests inside a Rust file out and counts a generic function once", () => {
  const file = "/repo/crates/engine/src/formula.rs";
  const lines = parseLcov(`SF:${file}\nDA:1,3\nDA:2,0\nDA:3,2\nDA:4,1\nend_of_record`, ROOT);
  const instance = (name: string, count: number) => ({
    name,
    count,
    filenames: [file],
    regions: [
      [1, 1, 1, 8, count, 0, 0, 0],
      [2, 1, 3, 8, 0, 0, 0, 0],
    ],
  });
  const test = {
    name: "_RNvNt_crate5tests_contract",
    count: 1,
    filenames: [file],
    regions: [[4, 1, 4, 8, 1, 0, 0, 0]],
  };
  const functions = [instance("_RNv_first", 0), instance("_RNv_second", 3), test];
  expect(withoutInlineTests(lines, { data: [{ functions }] }, ROOT)).toEqual([
    {
      path: "crates/engine/src/formula.rs",
      lines: new Map([
        [1, 3],
        [2, 0],
        [3, 2],
      ]),
      functions: { covered: 1, total: 1 },
      regions: { covered: 1, total: 2 },
    },
  ]);
});
