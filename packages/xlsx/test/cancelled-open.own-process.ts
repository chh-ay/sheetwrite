// Until a store takes them, the cells of an opened file lie in the engine's memory. A grid that
// closes during the open has to free them: otherwise that memory can never be released.
// `own-process.test.ts` in core runs this file alone, because a release waits for everything in
// the process that still holds the engine.

import { afterAll, beforeAll, expect, it } from "bun:test";

import { createGridFromSnapshot, initSheetwrite, releaseEngineMemory } from "@sheetwrite/core";
import { installCanvasTestStubs } from "@sheetwrite/core/testing";

import { xlsxAddon } from "../src/index.js";
import { chooseFile } from "./open-file.js";
import { book, sheet } from "./workbook-fixtures.js";

let restore: () => void;

beforeAll(async () => {
  restore = installCanvasTestStubs();
  await initSheetwrite({ addons: [xlsxAddon()] });
});
afterAll(() => restore());

/** Opens `file` and closes the grid after some turns. True when the file was open by then. */
async function open_and_close(file: File, turns: number, microtasks: number): Promise<boolean> {
  const host = document.createElement("div");
  document.body.append(host);
  const grid = createGridFromSnapshot(host, book([sheet("before", "Before")]));
  const { opened } = await chooseFile(grid, host, file);
  let is_open = false;
  const settled = opened.then(
    () => (is_open = true),
    () => {},
  );

  for (let turn = 0; turn < turns; turn++) await new Promise((next) => setImmediate(next));
  for (let turn = 0; turn < microtasks; turn++) await Promise.resolve();
  const was_open = is_open;
  grid.destroy();
  await settled;
  host.remove();
  return was_open;
}

// One file whose cells go straight to the store, and one whose cells TypeScript reads too.
it.each(["shared-formula.xlsx", "preserve-ExcelPivotTableSample.xlsx"])(
  "releases memory after a grid closed at any point of opening %s",
  async (name) => {
    const bytes = await Bun.file(new URL(`./fixtures/${name}`, import.meta.url)).arrayBuffer();
    const file = new File([bytes], name);
    let closed_early = 0;
    for (let turns = 0; turns < 24; turns++) {
      for (const microtasks of [0, 1, 2, 3, 5, 8, 13, 21, 34, 55]) {
        if (!(await open_and_close(file, turns, microtasks))) closed_early += 1;
      }
    }

    expect(closed_early).toBeGreaterThan(0);
    // Cells that one of them left behind would hold the memory for good.
    const released = releaseEngineMemory().then(() => "released");
    const answer = await Promise.race([released, Bun.sleep(5_000).then(() => "waits forever")]);
    expect(answer).toBe("released");
  },
  120_000,
);
