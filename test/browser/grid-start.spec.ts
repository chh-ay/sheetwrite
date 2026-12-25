import type { Page } from "@playwright/test";

import type { ColumnarData, CreateGridOptions, Workbook } from "../../packages/core/src/index.js";
import { expect, test } from "./fixtures.js";
import { canvas, open, ORIGIN, sales, start, state } from "./grid-start/page.js";
const amounts = (page: Page) =>
  page.evaluate(() =>
    [0, 1, 2].map(
      (row) => window.run.grid?.store.getCell({ sheet: "sales", row, col: 1 }).resolved,
    ),
  );
const host = (page: Page) => page.locator("#host");

test("the first grid shows before all of the engine is there, and does then what was typed @portability", async ({
  page,
}) => {
  const release = await open(page);
  await start(page, sales());
  await expect(canvas(page)).toBeVisible();
  expect(await state(page)).toBe("starting");

  // B1, where 12 stands: a click, a number and Enter, then a number in B2.
  const box = await canvas(page).boundingBox();
  await page.mouse.click((box?.x ?? 0) + 260, (box?.y ?? 0) + 36);
  await page.keyboard.type("70");
  await page.keyboard.press("Enter");
  await page.keyboard.type("80");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => window.run.changes)).toEqual([]);
  await expect(page.getByText("Still loading. Your input waits.").first()).toBeVisible();
  const reload_goes_on = await host(page).evaluate((element) =>
    element.dispatchEvent(new KeyboardEvent("keydown", { key: "F5", cancelable: true })),
  );
  expect(reload_goes_on).toBe(true);

  release();
  await expect.poll(() => state(page)).toBe("started");
  await expect.poll(() => amounts(page)).toEqual([70, 80, 9]);
  // The handlers were attached before anything happened, so none of it is lost.
  const changes = await page.evaluate(() => window.run.changes);
  expect(changes.filter((change) => typeof change === "number")).toEqual([1, 1]);
  expect(changes).toContain("selection while starting");
});

test("while a grid starts, changes of its sheets wait, and entries keep their cells @portability", async ({
  page,
}) => {
  const release = await open(page, /\/families\/rest\.wasm$/);
  const columns = ["Product", "Amount"].map((header) => ({ key: header, header, width: 160 }));
  const sheets = ["Sales", "Costs"].map((name) => ({ id: name, name, rowCount: 9, columns }));
  await start(page, {
    workbook: { activeSheet: "Sales", sheets },
    data: { rowCount: 3, columns: { Amount: [12, 4, 9] } },
  });
  const enter = async (text: string) => {
    const box = await canvas(page).boundingBox();
    await page.mouse.click((box?.x ?? 0) + 260, (box?.y ?? 0) + 72);
    await page.keyboard.type(text);
    await page.keyboard.press("Enter");
  };
  await page.getByRole("tab", { name: "Costs" }).waitFor();
  await enter("70");
  await page.getByRole("tab", { name: "Costs" }).click();
  await enter("80");
  // The key is for the cells of Sales. On a tab, which has the focus later, it deletes a sheet.
  await page.getByRole("tab", { name: "Sales" }).click();
  await page.keyboard.press("Delete");
  // A tab's new name goes to no cell.
  await page.getByRole("tab", { name: "Costs" }).dblclick();
  await page.keyboard.type("Plan");
  await page.keyboard.press("Enter");
  await page.getByRole("tab", { name: "Costs" }).focus();
  await expect(page.getByRole("button", { name: "Add sheet" })).toBeHidden();
  await canvas(page).click({ button: "right", position: { x: 260, y: 72 }, force: true });
  await page.waitForTimeout(300);
  await expect(page.getByRole("menuitem")).toHaveCount(0);
  expect(await state(page)).toBe("starting");
  release();

  await page.getByRole("menuitem", { name: "Insert" }).waitFor();
  const entered = await page.evaluate(() =>
    ["Sales", "Costs"].map(
      (sheet) => window.run.grid?.store.getCell({ sheet, row: 1, col: 1 }).resolved,
    ),
  );
  expect(entered).toEqual([70, 80]);
  await expect(page.getByRole("tab", { name: "Plan" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("tab")).toHaveCount(2);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Add sheet" })).toBeVisible();
});

for (const [name, enters, shown, tabs] of [
  ["is still open when the grid is ready", false, "Plan", ["Sales", "Plan"]],
  ["is refused", true, "Sales", ["Sales", "Costs"]],
] as const) {
  test(`while a grid starts, a tab's new name that ${name} goes to no cell @portability`, async ({
    page,
  }) => {
    const release = await open(page, /\/families\/rest\.wasm$/);
    const columns = [{ key: "a", header: "A", width: 160 }];
    const sheets = ["Sales", "Costs"].map((id) => ({ id, name: id, rowCount: 9, columns }));
    const data = { rowCount: 1, columns: { a: [12] } };
    await start(page, { workbook: { activeSheet: "Sales", sheets }, data });
    await page.getByRole("tab", { name: "Costs" }).dblclick();
    await page.keyboard.type(shown);
    if (enters) await page.keyboard.press("Enter");
    expect(await state(page)).toBe("starting");
    release();
    await expect.poll(() => state(page)).toBe("started");
    if (enters)
      await expect(page.getByText("Sheet name duplicates another sheet").first()).toBeVisible();
    else await page.keyboard.press("Enter");
    await expect(page.getByRole("tab")).toHaveText(tabs);
    const cells = await page.evaluate(() =>
      ["Sales", "Costs"].map(
        (sheet) => window.run.grid?.store.getCell({ sheet, row: 0, col: 0 }).resolved,
      ),
    );
    expect(cells).toEqual([12, null]);
  });
}

test("while a grid starts, a filter button opens its menu when the grid is ready @portability", async ({
  page,
}) => {
  const release = await open(page);
  const { workbook, data } = sales() as { workbook: Workbook; data: ColumnarData };
  const [sheet] = workbook.sheets;
  if (!sheet) throw new Error("sales() has a sheet");
  const range = { sheet: sheet.id, start: { row: 0, col: 0 }, end: { row: 2, col: 1 } };
  const filtered = { ...sheet, autoFilter: { range } };
  await start(page, { workbook: { ...workbook, sheets: [filtered] }, data });
  await expect(canvas(page)).toBeVisible();
  const box = await canvas(page).boundingBox();
  const press = () => page.mouse.click((box?.x ?? 0) + 294, (box?.y ?? 0) + 46);
  await press();
  await page.waitForTimeout(300);
  await expect(page.locator(".sheetwrite-autofilter")).toHaveCount(0);
  expect(await state(page)).toBe("starting");
  release();
  await expect(page.locator(".sheetwrite-autofilter")).toBeVisible();
});

/** The amounts after pressing keys and dragging over their rows. */
const INPUT: readonly [string, (number | null)[], (string | { from: number; to: number })[]][] = [
  ["moving the caret", [192, 7, 9], ["F2", "ArrowLeft", "9", "Enter", "7", "Enter"]],
  [
    "typing after Delete",
    [5, 48, 9],
    ["Delete", "5", "6", "Backspace", "Enter", "F2", "8", "Enter"],
  ],
  ["Delete after two drags", [null, null, 9], [{ from: 2, to: 1 }, { from: 0, to: 1 }, "Delete"]],
  ["undo after Enter", [12, 4, 9], ["5", "Enter", "ControlOrMeta+z"]],
  [
    "two clicks in a formula",
    [13, 4, 9],
    ["=", { from: 1, to: 1 }, "+", { from: 2, to: 2 }, "Enter"],
  ],
  // In the last row, because the help for the function covers the cells below it.
  [
    "a drag in a formula",
    [12, 4, 16],
    [{ from: 2, to: 2 }, "=", "S", "U", "M", "(", { from: 0, to: 1 }, ")", "Enter"],
  ],
];

for (const [name, expected, steps] of INPUT) {
  test(`${name}: the same as on a ready grid @portability`, async ({ page, context }) => {
    const act = async (target: Page): Promise<void> => {
      const box = await canvas(target).boundingBox();
      const at = (row: number) => [(box?.x ?? 0) + 260, (box?.y ?? 0) + 44 + 28 * row] as const;
      await target.mouse.click(...at(0));
      for (const step of steps) {
        if (typeof step === "string") {
          await target.keyboard.press(step);
          continue;
        }
        await target.mouse.move(...at(step.from));
        await target.mouse.down();
        await target.mouse.move(...at(step.to), { steps: 3 });
        await target.mouse.up();
      }
    };

    const release = await open(page);
    await start(page, sales());
    await expect(canvas(page)).toBeVisible();
    await act(page);
    expect(await state(page)).toBe("starting");
    release();

    const ready = await context.newPage();
    (await open(ready))();
    await start(ready, sales());
    await expect.poll(() => state(ready)).toBe("started");
    await act(ready);
    for (const target of [ready, page]) {
      await expect.poll(() => amounts(target)).toEqual(expected);
    }
  });
}

test("a copy that waited is what the paste after it brings, and a refused one brings nothing", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: ORIGIN });
  for (const [is_refused, third] of [
    [false, 12],
    [true, 9],
  ] as const) {
    const release = await open(page);
    await page.evaluate(async (refuses) => {
      await navigator.clipboard.writeText("copied before");
      const refuse = () => Promise.reject(new DOMException("no", "NotAllowedError"));
      if (refuses) Object.assign(navigator.clipboard, { write: refuse, writeText: refuse });
    }, is_refused);
    await start(page, sales());
    const box = await canvas(page).boundingBox();
    await page.mouse.click((box?.x ?? 0) + 260, (box?.y ?? 0) + 36);
    for (const key of ["c", "ArrowDown", "ArrowDown", "v"]) {
      await page.keyboard.press(key.length === 1 ? `ControlOrMeta+${key}` : key);
    }
    release();
    await expect.poll(() => state(page)).toBe("started");
    await expect.poll(() => amounts(page)).toEqual([12, 4, third]);
  }
});

/** A formula whose code is in the second file. */
const RARE = { kind: "formula", src: "=SUBTOTAL(9,B1:B2)" } as const;

test("grids that start together all show, whatever their formulas @portability", async ({
  page,
}) => {
  const release = await open(page);
  const second_file = page.waitForRequest(/rest\.wasm/);
  const sheets = [sales(undefined, RARE), sales(), sales(undefined, RARE)];
  const texts = page.evaluate(async (all) => {
    const grids = (all as Parameters<typeof window.core.createGrid>[1][]).map((options) => {
      const element = document.createElement("div");
      element.style.height = "200px";
      document.body.append(element);
      return window.core.createGrid(element, options);
    });
    const made = await Promise.all(grids);
    return made.map((grid) => grid.getCellText({ sheet: "sales", row: 2, col: 1 }));
  }, sheets as unknown[]);
  await second_file;
  release();
  expect(await texts).toEqual(["16", "9", "16"]);
});

for (const [name, options, third] of [
  ["a pattern", sales({ fill: { pattern: { style: "lightTrellis" } } }), 9],
  ["a rare formula", sales(undefined, RARE), 16],
] as const) {
  test(`${name} needs the second file, so its sheet shows after it @portability`, async ({
    page,
  }) => {
    const errors: Error[] = [];
    page.on("pageerror", (error) => errors.push(error));

    const release = await open(page);
    const second_file = page.waitForRequest(/rest\.wasm/);
    await start(page, options);
    await second_file;
    await expect(canvas(page)).toHaveCount(0);
    await expect(page.locator("#host > p")).toHaveCount(1);
    expect(await state(page)).toBe("starting");
    release();

    await expect.poll(() => state(page)).toBe("started");
    expect(await amounts(page)).toEqual([12, 4, third]);
    await expect(canvas(page)).toBeVisible();
    expect(errors).toEqual([]);
  });
}

test("a grid whose config holds the app's own code shows when all of the engine is there", async ({
  page,
}) => {
  const release = await open(page);
  const second_file = page.waitForRequest(/rest\.wasm/);
  await page.evaluate((options) => {
    window.start({ ...(options as CreateGridOptions), config: { keyboard: () => false } });
  }, sales() as unknown);
  await second_file;
  await page.waitForTimeout(300);
  await expect(canvas(page)).toHaveCount(0);
  release();
  await expect(canvas(page)).toBeVisible();
});

test("a start that is given up leaves the element as it was", async ({ page }) => {
  const release = await open(page);
  const before = await host(page).evaluate((element) => element.outerHTML);
  await start(page, sales());
  await expect(canvas(page)).toBeVisible();

  await page.evaluate(() => window.run.abort.abort());
  // At once, so that another grid can start in the element in the same task.
  expect(await host(page).evaluate((element) => element.outerHTML)).toBe(before);
  release();
  await expect.poll(() => state(page)).toBe("failed");
  expect((await page.evaluate(() => window.run.error))?.name).toBe("AbortError");
});

test("a broken document rejects with its reason and leaves the element as it was", async ({
  page,
}) => {
  const release = await open(page);
  const before = await host(page).evaluate((element) => element.outerHTML);
  await start(page, { snapshot: { version: "none" } });
  release();
  await expect.poll(() => state(page)).toBe("failed");
  expect((await page.evaluate(() => window.run.error))?.code).toBe("invalid-snapshot");
  expect(await host(page).evaluate((element) => element.outerHTML)).toBe(before);
});
