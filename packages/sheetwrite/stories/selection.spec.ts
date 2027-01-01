import { expect, type Page, test } from "@playwright/test";

import {
  COLUMN_WIDTH,
  first,
  middleOf,
  nextFrame,
  NUMBER_WIDTH,
  openStory,
  ROW_HEIGHT,
  textAt,
  TITLE_HEIGHT,
} from "./story.js";

/** Cells are named as in Excel, such as `B8`. */
function placeOf(cell: string): { x: number; y: number } {
  return middleOf(Number(cell.slice(1)) - 1, cell.charCodeAt(0) - 65);
}

async function pressCell(
  page: Page,
  cell: string,
  modifiers: ("Shift" | "ControlOrMeta")[] = [],
): Promise<void> {
  await page.locator(first).click({ position: placeOf(cell), modifiers });
}

async function drag(page: Page, from: { x: number; y: number }, to: { x: number; y: number }) {
  const box = (await page.locator(first).boundingBox())!;
  await page.mouse.move(box.x + from.x, box.y + from.y);
  await page.mouse.down();
  await page.mouse.move(box.x + to.x, box.y + to.y, { steps: 3 });
  await page.mouse.up();
}

/** The selected cells and the active one, such as `["B2:C3", "B2"]`. */
const selected = (page: Page): Promise<readonly [string, string]> =>
  page.evaluate(() => firstLook!.selected);

const cellText = (page: Page, cell: string): Promise<string> =>
  textAt(page, Number(cell.slice(1)) - 1, cell.charCodeAt(0) - 65);

const lookAt = (page: Page, cell: string) =>
  page.evaluate(
    ([row, column]) => firstLook!.lookAt(row!, column!),
    [Number(cell.slice(1)) - 1, cell.charCodeAt(0) - 65],
  );

test("a drag selects an area, and first enters what was typed elsewhere", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "B8");
  await page.keyboard.type("ab");
  await drag(page, placeOf("C4"), placeOf("E6"));
  expect(await selected(page)).toEqual(["C4:E6", "C4"]);
  await expect.poll(() => cellText(page, "B8")).toBe("ab");

  await drag(page, placeOf("E6"), placeOf("C4"));
  expect(await selected(page)).toEqual(["C4:E6", "E6"]);
});

test("Shift and a press extend from the cell where somebody has typed", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "B8");
  await page.keyboard.type("ab");
  await pressCell(page, "D10", ["Shift"]);
  expect(await selected(page)).toEqual(["B8:D10", "B8"]);
  await expect.poll(() => cellText(page, "B8")).toBe("ab");
});

test("Enter and Tab stay within the selected cells", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("B2"), placeOf("C3"));
  const active: string[] = [];
  for (const key of ["Enter", "Enter", "Tab", "Shift+Tab"]) {
    await page.keyboard.press(key);
    const [cells, cell] = await selected(page);
    expect(cells).toBe("B2:C3");
    active.push(cell);
  }
  expect(active).toEqual(["B3", "C2", "B3", "C2"]);

  await drag(page, placeOf("C2"), placeOf("C3"));
  for (const key of ["x", "Enter", "y", "Enter"]) await page.keyboard.press(key);
  expect(await selected(page)).toEqual(["C2:C3", "C2"]);
  await expect.poll(() => cellText(page, "C3")).toBe("y");
  expect(await cellText(page, "C2")).toBe("x");
});

test("Shift and an arrow extend the selection, and typing goes into its first cell", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "B5");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowRight");
  expect(await selected(page)).toEqual(["B5:C6", "B5"]);

  await page.keyboard.type("7");
  await page.keyboard.press("Enter");
  expect(await selected(page)).toEqual(["B5:C6", "B6"]);
  await expect.poll(() => cellText(page, "B5")).toBe("7");

  // Assumed and not recorded in Excel yet: it extends from the active cell to the old corner.
  await page.keyboard.press("Shift+ArrowDown");
  expect(await selected(page)).toEqual(["B6:C7", "B6"]);
});

test("whole rows and columns are selected by their headers and by keys", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "B8");
  await page.keyboard.type("ab");
  const title = (column: number) => ({
    x: NUMBER_WIDTH + (column + 0.5) * COLUMN_WIDTH,
    y: TITLE_HEIGHT / 2,
  });
  await drag(page, title(2), title(3));
  expect(await selected(page)).toEqual(["C:D", "C1"]);
  await expect.poll(() => cellText(page, "B8")).toBe("ab");

  const number = (row: number) => ({
    x: NUMBER_WIDTH / 2,
    y: TITLE_HEIGHT + (row + 0.5) * ROW_HEIGHT,
  });
  await drag(page, number(5), number(3));
  expect(await selected(page)).toEqual(["4:6", "A6"]);

  await drag(page, placeOf("B2"), placeOf("C4"));
  await page.keyboard.press("ControlOrMeta+Space");
  expect(await selected(page)).toEqual(["B:C", "B2"]);
  await drag(page, placeOf("B2"), placeOf("C4"));
  await page.keyboard.press("Shift+Space");
  expect(await selected(page)).toEqual(["2:4", "B2"]);
  await page.keyboard.press("ControlOrMeta+a");
  expect(await selected(page)).toEqual(["1:2000", "B2"]);
});

test("Delete and bold go to all selected areas, and each is one undo step", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("A5"), placeOf("B6"));
  await pressCell(page, "D8", ["ControlOrMeta"]);
  expect(await selected(page)).toEqual(["A5:B6,D8", "D8"]);

  await page.keyboard.press("Delete");
  await expect.poll(() => cellText(page, "D8")).toBe("");
  expect(await cellText(page, "B6")).toBe("");
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => cellText(page, "B6")).toBe("601");

  await page.keyboard.press("ControlOrMeta+b");
  await expect.poll(async () => (await lookAt(page, "A5")).bold).toBe(true);
  expect((await lookAt(page, "D8")).bold).toBe(true);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(async () => (await lookAt(page, "A5")).bold).toBeUndefined();
});

test("bold is decided when its turn comes, so twice quickly changes nothing", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "B5");
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await pressCell(page, "B5");
  await page.keyboard.press("ControlOrMeta+b");
  await page.keyboard.press("ControlOrMeta+b");
  await page.keyboard.press("ControlOrMeta+i");
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect.poll(async () => (await lookAt(page, "B5")).italic).toBe(true);
  expect((await lookAt(page, "B5")).bold).toBeUndefined();
  expect(await cellText(page, "B5")).toBe("2");
});

test("Ctrl+Enter fills all selected cells, and a formula follows its cell", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("D5"), placeOf("D3"));
  await page.keyboard.type("=A5");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect.poll(() => cellText(page, "D5")).toBe("500");
  expect(await cellText(page, "D3")).toBe("300");
  expect(await selected(page)).toEqual(["D3:D5", "D5"]);
  await expect(page.locator(first).getByRole("status").locator("p")).toHaveCount(0);

  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => cellText(page, "D5")).toBe("503");
  expect(await cellText(page, "D3")).toBe("303");
});

test("Backspace empties only the active cell and opens it, and Escape brings it back", async ({
  page,
}) => {
  await openStory(page);
  await drag(page, placeOf("A5"), placeOf("B6"));
  await page.keyboard.press("Backspace");
  expect(await page.evaluate(() => firstLook!.state.draft?.text)).toBe("");
  await page.keyboard.press("Escape");
  expect(await cellText(page, "A5")).toBe("500");

  await page.keyboard.press("Backspace");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "A5")).toBe("");
  expect(await cellText(page, "A6")).toBe("600");
  expect(await selected(page)).toEqual(["A5:B6", "A6"]);
});

test("a pointer held below the grid goes on selecting, and stops when it's let go", async ({
  page,
}) => {
  await openStory(page);
  const box = (await page.locator(first).boundingBox())!;
  const from = placeOf("C4");
  await page.mouse.move(box.x + from.x, box.y + from.y);
  await page.mouse.down();
  await page.mouse.move(box.x + from.x, box.y + box.height + 40);
  const lastRow = async (): Promise<number> =>
    Number((await selected(page))[0].split(":C")[1] ?? 0);
  await expect.poll(lastRow).toBeGreaterThan(200);
  await page.mouse.up();

  const [cells] = await selected(page);
  await nextFrame(page);
  expect((await selected(page))[0]).toBe(cells);
  await page.keyboard.type("7");
  await page.keyboard.press("Escape");
  expect(await selected(page)).toEqual([cells, "C4"]);
});

test("a formula takes an area and whole columns that are pointed at", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D8");
  await page.keyboard.type("=SUM(");
  await drag(page, placeOf("A1"), placeOf("B2"));
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(A1:B2");
  await page.keyboard.type(",");
  const title = { x: NUMBER_WIDTH + 0.5 * COLUMN_WIDTH, y: TITLE_HEIGHT / 2 };
  await drag(page, title, { ...title, x: title.x + COLUMN_WIDTH });
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(A1:B2,A:B");
});
