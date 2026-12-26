import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid } from "../src/types.js";
import { elementAdded, makeColumnarData, makeWorkbook } from "./fixtures.js";

let grid: Grid;
let host: HTMLDivElement;
let restore: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore = installCanvasTestStubs();
  host = document.createElement("div");
  document.body.append(host);
  grid = buildGrid(host, { workbook: makeWorkbook(), data: makeColumnarData() });
});

afterEach(() => {
  grid.destroy();
  host.remove();
  restore();
});

/** Runs the command and picks `file`; `null` cancels the picker. */
async function pick(file: File | null): Promise<{ readonly finished: Promise<void> }> {
  const added = elementAdded(host, 'input[type="file"]', HTMLInputElement);
  const finished = grid.actions.importCsv();
  const picker = await added;
  if (file === null) {
    picker.dispatchEvent(new Event("cancel"));
  } else {
    Object.defineProperty(picker, "files", { value: { item: () => file } });
    picker.dispatchEvent(new Event("change"));
  }

  return { finished };
}

function button(dialog: HTMLElement, label: string): HTMLButtonElement {
  const found = [...dialog.querySelectorAll("button")].find(
    ({ textContent: text_content }) => text_content === label,
  );
  if (!found) throw new Error(`No button ${label}`);
  return found;
}

const table_rows = (dialog: HTMLElement): string[][] =>
  [...dialog.querySelectorAll("tbody tr")].map((row) =>
    [...row.children].map(({ textContent: text_content }) => text_content ?? ""),
  );

/** Resolves once the preview in `dialog` starts with a row of `texts`. */
function previewed(dialog: HTMLElement, texts: readonly string[]): Promise<void> {
  const shown = Promise.withResolvers<void>();
  const wanted = JSON.stringify(texts);
  const observer = new MutationObserver(() => {
    if (JSON.stringify(table_rows(dialog)[0]) !== wanted) return;
    observer.disconnect();
    shown.resolve();
  });
  observer.observe(dialog, { childList: true, subtree: true });
  return shown.promise;
}

/** The control of the field called `label`. */
function field(dialog: HTMLElement, label: string): HTMLButtonElement {
  const wrapper = [...dialog.querySelectorAll("label")].find(({ textContent: text_content }) =>
    text_content?.startsWith(label),
  );
  const control = wrapper?.querySelector("button");
  if (!control) throw new Error(`No field ${label}`);
  return control;
}

const cell = (row: number, col: number) =>
  grid.store.getCell({ sheet: grid.getActiveSheet(), row, col }).resolved;

it("previews a file, reads it again as the user corrects it, and loads it as chosen", async () => {
  const dialog_added = elementAdded(host, "dialog", HTMLDialogElement);
  // The commas are in the text, so only the user knows that `:` splits the fields.
  const file = new File(["item:note\nPen:a, b\nInk:c, d\n"], "Stock.csv");
  const { finished } = await pick(file);
  const dialog = await dialog_added;
  expect(field(dialog, "Delimiter").textContent).toBe("Comma");
  expect(dialog.textContent).toContain("you can't undo that");

  const read_again = previewed(dialog, ["item", "note"]);
  const delimiter = field(dialog, "Delimiter");
  delimiter.value = ":";
  delimiter.dispatchEvent(new Event("change"));
  await read_again;
  expect(table_rows(dialog)).toEqual([
    ["item", "note"],
    ["Pen", "a, b"],
    ["Ink", "c, d"],
  ]);

  button(dialog, "Load").click();
  await finished;
  expect(grid.store.getWorkbook().sheets.map(({ name }) => name)).toEqual(["Stock"]);
  expect([cell(1, 0), cell(2, 1)]).toEqual(["Pen", "c, d"]);
  expect(grid.getCommandState("undo").disabled).toBe(true);
});

it("changes nothing when the user cancels the picker or the preview", async () => {
  const before = grid.exportSnapshot();
  await (
    await pick(null)
  ).finished;

  const dialog_added = elementAdded(host, "dialog", HTMLDialogElement);
  const { finished } = await pick(new File(["a,b\n"], "a.csv"));
  button(await dialog_added, "Cancel").click();
  await finished;

  expect(grid.exportSnapshot()).toEqual(before);
});

it("offers the first rows of a file with more rows than a sheet holds", async () => {
  const most = 1_048_576;
  const file = new File(["1\n".repeat(most + 1)], "Long.csv");
  const preview_added = elementAdded(host, "dialog", HTMLDialogElement);
  const { finished } = await pick(file);
  const question_added = elementAdded(host, 'dialog[role="alertdialog"]', HTMLDialogElement);
  button(await preview_added, "Load").click();

  const question = await question_added;
  expect(question.textContent).toContain("first 1,048,576");
  expect(grid.getActiveSheet()).toBe("s1");
  button(question, "Load").click();
  await finished;

  expect(grid.store.getWorkbook().sheets[0]?.rowCount).toBe(most);
  expect(cell(most - 1, 0)).toBe(1);
  expect(host.textContent).toContain("Imported Long.csv with one thing to check.");
});

it("offers the rows before the one that makes a file too wide", async () => {
  const narrow = 200_000;
  const wide_row = `${Array.from({ length: 100 }, (_unused, column) => column).join(",")}\n`;
  const file = new File(["1,2,3,4,5\n".repeat(narrow), wide_row.repeat(3)], "Wide.csv");
  const preview_added = elementAdded(host, "dialog", HTMLDialogElement);
  const { finished } = await pick(file);
  const question_added = elementAdded(host, 'dialog[role="alertdialog"]', HTMLDialogElement);
  button(await preview_added, "Load").click();

  const question = await question_added;
  expect(question.textContent).toContain("first 200,000");
  button(question, "Load").click();
  await finished;

  expect(grid.store.getWorkbook().sheets[0]).toMatchObject({ rowCount: narrow });
  expect(cell(narrow - 1, 4)).toBe(5);
});
