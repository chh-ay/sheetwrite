// `own-process.test.ts` in core runs this file alone, because it fills the engine's memory, which
// every workbook of a process shares.

import { expect, it } from "bun:test";

import type { Grid } from "@sheetwrite/core";

import { chooseFile } from "./open-file.js";
import { rawXlsx, worksheet } from "./raw-opc.js";
import { book, sheet } from "./workbook-fixtures.js";

const MIB = 1024 * 1024;
/** Enough for edits, and less than the file needs. */
const FREE_MIB = 16;
const ROWS = 60_000;
const COLUMNS = "ABCDE";

interface EngineMemory {
  __wbindgen_malloc(bytes: number, align: number): number;
  __wbindgen_free(address: number, bytes: number, align: number): void;
}

/** The exports of each engine, in the order they start: the first is the grid's. */
const engines: EngineMemory[] = [];
WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
  construct(target, given) {
    const instance = Reflect.construct(target, given) as WebAssembly.Instance;
    if ("__wbindgen_malloc" in instance.exports) {
      engines.push(instance.exports as unknown as EngineMemory);
    }
    return instance;
  },
});

/** Takes all memory of the engine but `FREE_MIB`. The returned function gives it back. */
function fill_memory(engine: EngineMemory): () => void {
  const taken: number[] = [];
  try {
    for (;;) taken.push(engine.__wbindgen_malloc(MIB, 1));
  } catch (error) {
    if (taken.length < FREE_MIB) throw error;
  }

  const give_back = (addresses: readonly number[]): void => {
    for (const address of addresses) engine.__wbindgen_free(address, MIB, 1);
  };
  give_back(taken.splice(-FREE_MIB));
  return () => give_back(taken.splice(0));
}

function large_file(): File {
  const rows = Array.from({ length: ROWS }, (_, index) => {
    const row = index + 1;
    const cells = Array.from(
      COLUMNS,
      (column, at) => `<c r="${column}${row}"><v>${row * 7 + at}.5</v></c>`,
    );
    return `<row r="${row}">${cells.join("")}</row>`;
  });
  const bytes = rawXlsx({ sheets: [{ xml: worksheet(`<sheetData>${rows.join("")}</sheetData>`) }] });
  return new File([new Uint8Array(bytes)], "large.xlsx");
}

/** Opens `file` in place of a workbook with unsaved edits, which the grid asks about first. */
async function replace_with(file: File, grid: Grid, host: HTMLElement): Promise<void> {
  const { opened } = await chooseFile(grid, host, file);
  for (;;) {
    const buttons = [...document.querySelectorAll("button")];
    const replace = buttons.find((button) => button.textContent === "Replace");
    if (replace !== undefined) {
      replace.click();
      return opened;
    }

    await new Promise((next) => setImmediate(next));
  }
}

it("refuses a file that is too large for the memory left, and leaves the open workbook alone", async () => {
  // The engine starts only after its memory can be watched.
  const { createGridFromSnapshot, initSheetwrite } = await import("@sheetwrite/core");
  const { installCanvasTestStubs } = await import("@sheetwrite/core/testing");
  const { xlsxAddon } = await import("../src/index.js");
  const restore = installCanvasTestStubs();
  await initSheetwrite({ addons: [xlsxAddon()] });
  const [engine] = engines;
  if (engine === undefined) throw new Error("the engine did not start");

  const host = document.createElement("div");
  document.body.append(host);
  const grid = createGridFromSnapshot(host, book([sheet("open", "Open", [[1, 0]])]));
  const at = (col: number) => ({ sheet: "open", row: 0, col });
  const set_a1 = (value: number) =>
    grid.applyTransaction({
      patches: [{ op: "set", addr: at(0), value: { kind: "literal", value } }],
    }).status;
  grid.applyTransaction({
    patches: [{ op: "set", addr: at(1), value: { kind: "formula", src: "=A1*2" } }],
  });
  set_a1(21);
  const file = large_file();

  const give_back = fill_memory(engine);
  await expect(replace_with(file, grid, host)).rejects.toMatchObject({ code: "resource-limit" });

  expect(grid.store.getCell(at(1)).resolved).toBe(42);
  expect(set_a1(50)).toBe("applied");
  expect(grid.store.getCell(at(1)).resolved).toBe(100);
  grid.undo();
  grid.undo();
  expect(grid.store.getCell(at(1)).resolved).toBe(2);

  give_back();
  await replace_with(file, grid, host);
  expect(grid.store.getWorkbook().sheets[0]?.rowCount).toBe(ROWS);

  grid.destroy();
  restore();
}, 60_000);
