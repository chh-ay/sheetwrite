import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import {
  type FormulaFunctionDefinition,
  type FormulaFunctionMetadata,
  functionsAddon,
} from "../src/functions.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { GridConfig } from "../src/types.js";
import { answerDialog, elementAdded, makeWorkbook } from "./fixtures.js";

const RIBBON_MODULE = "../src/ribbon/ribbon.js";

const TAX_RATE: FormulaFunctionMetadata = {
  name: "TAXRATE",
  description: "Sales tax rate of a region.",
  category: "Store",
  arguments: [
    { name: "region", types: ["text"] },
    { name: "year", types: ["number"], optional: true },
  ],
  returnKind: "number",
};

let restore: () => void;
const cleanups: (() => void)[] = [];

beforeAll(async () => {
  await initSheetwrite({ addons: [functionsAddon()] });
  // Load the chrome chunk once, so each grid's own import resolves at once.
  await import(RIBBON_MODULE);
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
  restore();
});

/** Command state changes reach the chrome in a microtask; toolbar fits wait a frame. */
function settled(): Promise<void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  requestAnimationFrame(() => queueMicrotask(resolve));
  return promise;
}

const TAX_RATE_FUNCTION: FormulaFunctionDefinition = {
  metadata: TAX_RATE,
  implementation: () => 0.2,
};

async function setup(config: GridConfig, functions: readonly FormulaFunctionDefinition[]) {
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 900 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);
  const grid = buildGrid(host, { workbook: makeWorkbook(3), config, addons: { functions } });
  cleanups.push(() => grid.destroy());
  await import(RIBBON_MODULE);
  await settled();
  return { grid, host };
}

function tab(host: HTMLElement, name: string): HTMLElement {
  const found = [...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')].find(
    (candidate) => candidate.textContent === name,
  );
  if (found === undefined) throw new Error(`no ribbon tab "${name}"`);
  return found;
}

function type(input: HTMLInputElement, text: string): void {
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

it("Formulas › Insert Function finds a function by what it does and fills its arguments", async () => {
  const { grid, host } = await setup({ ribbon: true }, [TAX_RATE_FUNCTION]);
  const cell = { sheet: "s1", row: 1, col: 0 };
  grid.setSelection({ kind: "cell", addr: cell });
  await settled();
  tab(host, "Formulas").click();
  host.querySelector<HTMLButtonElement>('[data-command="insertFunction"]')?.click();

  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  const search = dialog.querySelector<HTMLInputElement>("input[type=search]");
  if (search === null) throw new Error("no search field");
  type(search, "sales region");
  const options = [...dialog.querySelectorAll('[role="option"]')];
  expect(options.map((option) => option.textContent)).toEqual(["TAXRATE"]);
  expect(dialog.querySelector('[role="status"]')?.textContent).toBe(
    "TAXRATE(region, [year])Sales tax rate of a region.",
  );

  // The category the host named, beside the built-in ones.
  dialog.querySelector<HTMLButtonElement>(".sheetwrite-select")?.click();
  const categories = [...dialog.querySelectorAll(".sheetwrite-dropdown [role=option]")];
  expect(categories.map((option) => option.textContent)).toContain("Store");
  expect(categories.map((option) => option.textContent)).not.toContain("Custom");

  await answerDialog(host, "OK");
  const panel = await elementAdded(host, ".sheetwrite-panel", HTMLElement);
  const editor = host.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor");
  expect(editor?.value).toBe("=TAXRATE()");
  const fields = [...panel.querySelectorAll<HTMLInputElement>("input")];
  expect(fields.map((field) => field.labels?.[0]?.textContent)).toEqual(["region", "year"]);

  // An optional argument left empty leaves no comma behind.
  fields[1]?.focus();
  expect(editor?.value).toBe("=TAXRATE()");
  if (fields[0] !== undefined) type(fields[0], '"EU"');
  if (fields[1] !== undefined) type(fields[1], "2026");
  expect(editor?.value).toBe('=TAXRATE("EU",2026)');
  if (fields[1] !== undefined) type(fields[1], "");
  expect(editor?.value).toBe('=TAXRATE("EU")');
  [...panel.querySelectorAll("button")].find((button) => button.textContent === "OK")?.click();
  expect(grid.store.getFormula(cell)).toBe('=TAXRATE("EU")');
  expect(host.querySelector(".sheetwrite-panel-host")?.hasAttribute("hidden")).toBe(true);
});

/** Opens Function Arguments on `formula`, stored in A1. */
async function open_arguments(formula: string) {
  const { grid, host } = await setup({ ribbon: true }, []);
  const cell = { sheet: "s1", row: 0, col: 0 };
  grid.applyTransaction({
    patches: [{ op: "set", addr: cell, value: { kind: "formula", src: formula } }],
  });
  grid.setSelection({ kind: "cell", addr: cell });
  await settled();
  grid.actions.insertFunction();

  await elementAdded(host, ".sheetwrite-panel", HTMLElement);
  const field = (index: number): HTMLInputElement => {
    const input = host.querySelectorAll<HTMLInputElement>(".sheetwrite-panel input")[index];
    if (input === undefined) throw new Error(`no field ${index}`);
    return input;
  };
  const store = (): string | null => {
    [...host.querySelectorAll<HTMLButtonElement>(".sheetwrite-panel button")]
      .find((button) => button.textContent === "OK")
      ?.click();
    if (host.querySelector("textarea.sheetwrite-editor") !== null) throw new Error("OK refused it");
    return grid.store.getFormula(cell);
  };
  const press_again = async (): Promise<void> => {
    grid.actions.insertFunction();
    await settled();
    await settled();
  };
  return { field, store, press_again };
}

// `=VLOOKUP(3,A1:B4,2,)` asks for an exact match, `=VLOOKUP(3,A1:B4,2)` for the next smaller one.
it.each(["=VLOOKUP(3,A1:B4,2,)", "=IF(1=2,5,)", "=IF(1=1,,)", "=ROUND(2.567,)", "=SUM(1,,2)"])(
  "Function Arguments keeps the empty arguments of %s",
  async (formula) => {
    const { field, store } = await open_arguments(formula);
    for (const index of [1, 0]) field(index).focus();

    expect(store()).toBe(formula);
  },
);

it("Function Arguments keeps an empty last argument while other fields change", async () => {
  const edited = await open_arguments("=VLOOKUP(3,A1:B4,2,)");
  type(edited.field(0), "4");
  expect(edited.store()).toBe("=VLOOKUP(4,A1:B4,2,)");

  const cleared = await open_arguments("=VLOOKUP(3,A1:B4,2,)");
  type(cleared.field(3), "TRUE");
  type(cleared.field(3), "");
  expect(cleared.store()).toBe("=VLOOKUP(3,A1:B4,2,)");
});

it("Function Arguments takes back only the commas it added", async () => {
  const { field, store } = await open_arguments("=XLOOKUP(1,A1:A2,)");
  type(field(5), "-1");
  type(field(5), "");

  expect(store()).toBe("=XLOOKUP(1,A1:A2,)");
});

it("Insert Function pressed again leaves the arguments of the same call as they are", async () => {
  const { field, store, press_again } = await open_arguments("=VLOOKUP(3,A1:B4,2)");
  const last = field(3);
  type(last, "FALSE");
  await press_again();

  expect(field(3) === last).toBe(true);
  type(field(3), "");
  expect(store()).toBe("=VLOOKUP(3,A1:B4,2)");
});

it("Insert Function does nothing in a cell the user moved to while its code loaded", async () => {
  const { grid, host } = await setup({ ribbon: true }, []);
  const started = { sheet: "s1", row: 0, col: 0 };
  grid.applyTransaction({
    patches: [{ op: "set", addr: started, value: { kind: "formula", src: "=SUM(1,2)" } }],
  });
  grid.setSelection({ kind: "cell", addr: started });
  grid.actions.insertFunction();
  grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });

  await settled();
  await settled();
  expect(host.querySelector("textarea.sheetwrite-editor")).toBeNull();
  expect(host.querySelector(".sheetwrite-dialog")).toBeNull();

  // Two presses while it loads open one dialog.
  grid.actions.insertFunction();
  grid.actions.insertFunction();
  await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  await settled();
  expect(host.querySelectorAll(".sheetwrite-dialog")).toHaveLength(1);
  await answerDialog(host, "Cancel");
});

it("closing Function Arguments without OK leaves the cell as it was", async () => {
  const { grid, host } = await setup({ ribbon: true }, []);
  const cell = { sheet: "s1", row: 0, col: 0 };
  grid.applyTransaction({
    patches: [{ op: "set", addr: cell, value: { kind: "formula", src: "=SUM(1,2)" } }],
  });
  grid.setSelection({ kind: "cell", addr: cell });
  await settled();
  tab(host, "Formulas").click();
  host.querySelector<HTMLButtonElement>('[data-command="insertFunction"]')?.click();

  // A stored formula goes straight to the arguments of its call.
  const panel = await elementAdded(host, ".sheetwrite-panel", HTMLElement);
  const fields = [...panel.querySelectorAll<HTMLInputElement>("input")];
  expect(fields.map((field) => field.value)).toEqual(["1", "2", ""]);

  if (fields[0] !== undefined) type(fields[0], "100");
  panel.querySelector<HTMLButtonElement>(".sheetwrite-panel-close")?.click();
  expect(host.querySelector("textarea.sheetwrite-editor")).toBeNull();
  expect(grid.store.getFormula(cell)).toBe("=SUM(1,2)");
});
