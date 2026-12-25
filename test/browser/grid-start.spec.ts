import type { Page } from "@playwright/test";

import type { CellScalar, CellValue } from "../../packages/core/src/index.js";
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

/** Presses keys and drags over the amounts, `from` to `to`; both grids get the same. */
const INPUT: Readonly<Record<string, (string | { from: number; to: number })[]>> = {
  "Backspace while typing": ["1", "2", "3", "Backspace", "4", "Enter"],
  "Backspace after F2": ["F2", "Backspace", "9", "Enter"],
  "Delete after two drags": [{ from: 2, to: 1 }, { from: 0, to: 2 }, "Delete"],
  "undo after Enter": ["5", "Enter", "ControlOrMeta+z"],
};

for (const [name, steps] of Object.entries(INPUT)) {
  test(`${name}: the same as on a ready grid @portability`, async ({ page, context }) => {
    const act = async (target: Page): Promise<void> => {
      const box = await canvas(target).boundingBox();
      const at = (row: number) => [(box?.x ?? 0) + 260, (box?.y ?? 0) + 36 + 24 * row] as const;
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
    const expected = await amounts(ready);
    await expect.poll(() => state(page)).toBe("started");
    await expect.poll(() => amounts(page)).toEqual(expected);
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

test("grids that start together all show, whatever their formulas @portability", async ({
  page,
}) => {
  const release = await open(page);
  const formula = { kind: "formula", src: '=SUMPRODUCT((A1:A2="Pen")*B1:B2)' } as const;
  const sheets = [sales(undefined, formula), sales(), sales(undefined, formula)];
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
  await expect(page.locator("canvas").nth(2)).toBeVisible();
  release();
  expect(await texts).toEqual(["4", "9", "4"]);
});

test("a workbook that needs the second file at once starts again, unseen @portability", async ({
  page,
}) => {
  const errors: Error[] = [];
  page.on("pageerror", (error) => errors.push(error));

  const release = await open(page);
  // Patterns are rare, so their code is in the second file.
  await start(page, sales({ fill: { pattern: { style: "lightTrellis" } } }));
  await expect(canvas(page)).toHaveCount(0);
  expect(await state(page)).toBe("starting");
  release();

  await expect.poll(() => state(page)).toBe("started");
  expect(await amounts(page)).toEqual([12, 4, 9]);
  await expect(page.locator("#host > p")).toHaveCount(1);
  await expect(canvas(page)).toBeVisible();
  expect(errors).toEqual([]);
});

const drawn = (page: Page) => page.evaluate(() => window.drawn);

test("a formula that needs the second file holds back only what depends on it @portability", async ({
  page,
}) => {
  const release = await open(page);
  const literal = (value: CellScalar): CellValue => ({ kind: "literal", value });
  const formula = (src: string): CellValue => ({ kind: "formula", src });
  const sheet = (id: string, order: number, values: CellValue[]) => ({
    id,
    name: id,
    order,
    rowCount: 20,
    columns: [{ key: "a", header: "A", width: 160 }],
    cells: [
      {
        startRow: 0,
        startCol: 0,
        rowCount: values.length,
        colCount: 1,
        cells: values.map((value, rowOffset) => ({
          rowOffset,
          colOffset: 0,
          value,
          // The file saved a result for the waiting formula alone.
          ...(rowOffset === 1 && order === 0 ? { saved: { kind: "literal", value: 777 } } : {}),
        })),
      },
    ],
  });
  await start(page, {
    snapshot: {
      schemaVersion: 2,
      workbook: {
        activeSheet: "first",
        namedRanges: [
          {
            name: "Waiting",
            range: { sheet: "first", start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
          },
        ],
      },
      sheets: [
        sheet("first", 0, [
          literal(5_000),
          formula("=SUMPRODUCT((A1:A1>1)*A1:A1)"),
          formula("=A2*2+100"),
          formula("=SUM(A1:A2)+200"),
          formula("=Waiting+300"),
          formula("=second!A1+400"),
        ]),
        sheet("second", 1, [formula("=first!A2+50")]),
      ],
    },
  });
  await expect.poll(() => drawn(page)).toContain("777");
  expect(await state(page)).toBe("starting");
  // The numbers of the rows are small.
  const numbers = (await drawn(page)).map(Number).filter((value) => value > 20);
  expect([...new Set(numbers)].toSorted((a, b) => a - b)).toEqual([777, 5_000]);

  release();
  await expect.poll(() => state(page)).toBe("started");
  const texts = await page.evaluate(() =>
    [0, 1, 2, 3, 4, 5].map((row) => window.run.grid?.getCellText({ sheet: "first", row, col: 0 })),
  );
  expect(texts).toEqual(["5000", "5000", "10100", "10200", "5300", "5450"]);
  await expect(page.getByRole("tab", { name: "second" })).toBeVisible();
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
