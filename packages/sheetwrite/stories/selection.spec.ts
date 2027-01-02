import { expect, type Page, test } from "@playwright/test";

import {
  COLUMN_WIDTH,
  copyText,
  first,
  middleOf,
  nextFrame,
  NUMBER_WIDTH,
  openStory,
  pictureOf,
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

const title = (column: number): { x: number; y: number } => ({
  x: NUMBER_WIDTH + (column + 0.5) * COLUMN_WIDTH,
  y: TITLE_HEIGHT / 2,
});
const number = (row: number): { x: number; y: number } => ({
  x: NUMBER_WIDTH / 2,
  y: TITLE_HEIGHT + (row + 0.5) * ROW_HEIGHT,
});

/** Whether one can see the field, where typing goes. */
const isFieldInSight = (page: Page): Promise<boolean> =>
  page.evaluate(() => {
    const grid = document.querySelector("#first .sheetwrite-grid")!.getBoundingClientRect();
    const field = document.querySelector("#first textarea")!.getBoundingClientRect();
    const isInside = field.top >= grid.top && field.bottom <= grid.bottom;
    return isInside && field.left >= grid.left && field.right <= grid.right;
  });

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

const mergeCells = (page: Page, ...areas: string[]): Promise<void> =>
  page.evaluate(
    async (areas) => {
      const { workbook, nextFrame } = firstLook!;
      for (const area of areas) workbook.merge(area);
      await workbook.edit([{ action: "writeCells", target: "Data!CV2000", values: 1 }]);
      await nextFrame();
    },
    areas.length > 0 ? areas : ["C3:D5"],
  );

/** From now on nothing is drawn, until `release` is called. */
const holdFrames = (page: Page): Promise<void> =>
  page.evaluate(() => {
    const held: FrameRequestCallback[] = [];
    const ask = globalThis.requestAnimationFrame;
    globalThis.requestAnimationFrame = (callback) => held.push(callback);
    const release = (): void => {
      globalThis.requestAnimationFrame = ask;
      for (const callback of held) ask(callback);
    };
    Object.assign(globalThis, { held, release });
  });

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

test("Control adds an area, but on a Mac it's the right click", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("D5"), placeOf("D6"));
  await page.keyboard.down("Control");
  await drag(page, placeOf("D6"), placeOf("D7"));
  await page.keyboard.up("Control");
  const isMac = await page.evaluate(() => navigator.platform.startsWith("Mac"));
  expect(await selected(page)).toEqual(isMac ? ["D5:D6", "D5"] : ["D5:D6,D6:D7", "D6"]);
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
});

/** Recorded in Excel with real keys, after B2:C4 was dragged (question 150). */
for (const [moves, keys, cells] of [
  [["Tab"], ["ArrowDown"], "B6:C9"],
  [["Tab"], ["ArrowUp"], "B6:C7"],
  [["Tab"], ["ArrowRight"], "C6:C8"],
  [["Tab", "Enter"], ["ArrowDown", "ArrowUp"], "B5:C9"],
] as const) {
  test(`Shift and ${keys.join(", ")} after ${moves.join(", ")} move one edge`, async ({ page }) => {
    await openStory(page);
    await drag(page, placeOf("B6"), placeOf("C8"));
    for (const move of moves) await page.keyboard.press(move);
    const [, active] = await selected(page);
    for (const key of keys) await page.keyboard.press(`Shift+${key}`);
    expect(await selected(page)).toEqual([cells, active]);
  });
}

/** Recorded in Excel with real keys, with C3:D5 merged. Each key, and what is selected after it. */
for (const [start, steps] of [
  ["B4", "Right C3:D5, Right E4, Right F4"],
  ["B5", "Right C3:D5, Right E5"],
  ["E4", "Left C3:D5, Left B4"],
  ["C2", "Down C3:D5, Down C6"],
  ["D2", "Down C3:D5, Down D6"],
  ["C2", "Enter C3:D5, Enter C6"],
  ["B4", "Tab C3:D5, Tab E4, Enter B5"],
  ["B4", "Shift+Right B3:D5, Shift+Right B3:E5, Shift+Left B3:D5, Shift+Left B3:B5"],
  ["C2", "Shift+Down C2:D5, Shift+Down C2:D6, Shift+Up C2:D5, Shift+Up C2:D2"],
  ["C4", "ControlOrMeta+Space C:D"],
  ["D5", "Shift+Space 3:5"],
] as const) {
  test(`with merged cells, from ${start}: ${steps}`, async ({ page }) => {
    await openStory(page);
    await mergeCells(page);
    await pressCell(page, start);
    for (const step of steps.split(", ")) {
      const [key, cells] = step.split(" ") as [string, string];
      await page.keyboard.press(key.replace(/(Left|Right|Up|Down)$/, "Arrow$1"));
      expect((await selected(page))[0]).toBe(cells);
    }
  });
}

/** Recorded as well: wherever one presses, it goes on from the first row and column. */
for (const pressed of ["D4", "C5"]) {
  test(`pressed on ${pressed} of merged cells, keys go on from the first one`, async ({ page }) => {
    await openStory(page);
    await mergeCells(page);
    const went: string[] = [];
    for (const key of [
      "Enter",
      "Tab",
      "ArrowDown",
      "ArrowRight",
      "Shift+Enter",
      "Shift+Tab",
      "Shift+ArrowDown",
      "ArrowUp",
      "ArrowLeft",
    ]) {
      await pressCell(page, pressed);
      expect(await selected(page)).toEqual(["C3:D5", "C3"]);
      await page.keyboard.press(key);
      went.push((await selected(page))[0]);
    }
    expect(went.join()).toBe("C6,E3,C6,E3,C2,B3,C3:D6,C2,B3");
  });
}

test("a press on merged cells scrolls nothing, and typing shows their first row", async ({
  page,
}) => {
  await openStory(page);
  await mergeCells(page, "B2:D30");
  await page.locator(first).hover({ position: placeOf("F5") });
  await page.mouse.wheel(0, 9 * ROW_HEIGHT);
  await nextFrame(page);
  await pressCell(page, "C6");
  expect(await selected(page)).toEqual(["B2:D30", "B2"]);
  await nextFrame(page);
  await pressCell(page, "F5");
  expect(await selected(page)).toEqual(["F14", "F14"]);

  await pressCell(page, "C6");
  await page.keyboard.type("x");
  await nextFrame(page);
  const field = (await page.locator(`${first} textarea`).boundingBox())!;
  const grid = (await page.locator(first).boundingBox())!;
  expect(field.y - grid.y).toBe(TITLE_HEIGHT);
  await page.keyboard.press("Enter");
  expect(await selected(page)).toEqual(["B31", "B31"]);
  await expect.poll(() => cellText(page, "B2")).toBe("x");
});

test("with merged cells, drags take them whole and Enter meets them once", async ({ page }) => {
  await openStory(page);
  await mergeCells(page);
  await drag(page, placeOf("B2"), placeOf("C3"));
  expect(await selected(page)).toEqual(["B2:D5", "B2"]);
  await drag(page, placeOf("D4"), placeOf("B4"));
  expect(await selected(page)).toEqual(["B3:D5", "C3"]);
  await page.locator(first).click({ position: title(2) });
  expect(await selected(page)).toEqual(["C:C", "C1"]);

  await drag(page, placeOf("B2"), placeOf("E6"));
  const seen: string[] = [];
  for (let count = 0; count < 16; count++) {
    await page.keyboard.press("Enter");
    seen.push((await selected(page))[1]);
  }
  expect(seen.join()).toBe("B3,B4,B5,B6,C2,C3,C6,D2,D6,E2,E3,E4,E5,E6,B2,B3");
});

/** A1:T2000 is filled. Row 9 gets a gap in D9:F9 and column E one in E7, and B3 is locked. */
const farKeys: readonly [string, readonly string[], readonly [string, string]][] = [
  ["D5", ["Mod+ArrowDown"], ["D8", "D8"]],
  ["D5", ["Mod+ArrowDown", "Mod+ArrowDown"], ["D10", "D10"]],
  ["D5", ["Mod+ArrowRight", "Mod+ArrowRight"], ["CV5", "CV5"]],
  ["D5", ["End", "ArrowDown", "ArrowDown"], ["D9", "D9"]],
  ["D5", ["End", "End", "ArrowDown"], ["D6", "D6"]],
  ["D5", ["End", "Escape", "ArrowDown"], ["D8", "D8"]],
  ["D5", ["End", "Mod+ArrowDown", "ArrowDown"], ["D10", "D10"]],
  ["D5", ["End", "PageDown", "ArrowUp"], ["D10", "D10"]],
  ["D5", ["Mod+Shift+ArrowDown"], ["D5:D8", "D5"]],
  ["D5", ["Mod+Shift+ArrowDown", "Mod+Shift+ArrowLeft"], ["A5:D8", "D5"]],
  ["D5", ["Shift+ArrowDown", "Mod+Shift+ArrowUp"], ["D1:D5", "D5"]],
  ["D5", ["Shift+ArrowRight", "Mod+Shift+ArrowDown"], ["D5:E8", "D5"]],
  ["E5", ["Shift+ArrowLeft", "Mod+Shift+ArrowDown"], ["D5:E6", "E5"]],
  ["D5", ["Shift+ArrowDown", "Shift+ArrowDown", "Mod+Shift+ArrowRight"], ["D5:T7", "D5"]],
  ["D5", ["Home"], ["A5", "A5"]],
  ["D5", ["Shift+Home"], ["A5:D5", "D5"]],
  ["D5", ["Mod+Home"], ["A1", "A1"]],
  ["D5", ["Mod+End"], ["T2000", "T2000"]],
  ["D5", ["End", "Home", "ArrowUp"], ["T1999", "T1999"]],
  ["D5", ["Mod+Shift+End"], ["D5:T2000", "D5"]],
  ["D5", ["Mod+Shift+Home"], ["A1:D5", "D5"]],
  ["D5", ["PageDown", "PageUp"], ["D5", "D5"]],
  ["D5", ["PageUp"], ["D1", "D1"]],
];

test("the far keys go where Excel's do, also with Shift", async ({ page }) => {
  await openStory(page);
  await page.evaluate(() =>
    firstLook!.workbook.edit([{ action: "clearCells", target: "Data!D9:F9,E7" }]),
  );
  for (const [from, keys, expected] of farKeys) {
    await page.evaluate(() => firstLook!.first.run("selectAll"));
    await page.keyboard.press("ControlOrMeta+Home");
    await nextFrame(page);
    await pressCell(page, from);
    for (const key of keys) await page.keyboard.press(key.replace("Mod", "ControlOrMeta"));
    expect([keys, await selected(page)]).toEqual([keys, expected]);
  }
});

test("a far key enters the typed text first, and Home stops at the frozen columns", async ({
  page,
}) => {
  await openStory(page, "?frozen");
  await pressCell(page, "D5");
  await page.keyboard.type("typed");
  await page.keyboard.press("PageDown");
  await expect.poll(() => cellText(page, "D5")).toBe("typed");
  await page.keyboard.press("Home");
  expect((await selected(page))[1]).toMatch(/^B\d+$/);
  await page.keyboard.press("ControlOrMeta+Home");
  expect(await selected(page)).toEqual(["B3", "B3"]);
});

test("Page Down moves the view with the active cell, which keeps its place", async ({ page }) => {
  await openStory(page, "?frozen");
  const field = page.locator(first).getByRole("textbox");
  await pressCell(page, "D9");
  await nextFrame(page);
  const before = await field.boundingBox();
  const rowAfter = async (key: string): Promise<number> => {
    await page.keyboard.press(key);
    await nextFrame(page);
    return Number((await selected(page))[1].slice(1));
  };
  const rows = (await rowAfter("PageDown")) - 9;
  expect(rows).toBeGreaterThan(5);
  expect(await field.boundingBox()).toEqual(before);
  expect(await rowAfter("PageDown")).toBe(9 + 2 * rows);
  expect(await field.boundingBox()).toEqual(before);
  expect(await rowAfter("PageUp")).toBe(9 + rows);
  expect(await field.boundingBox()).toEqual(before);
});

test("the grid follows each change of the screen's pixels", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium lets a test change the screen");
  await openStory(page);
  const session = await page.context().newCDPSession(page);
  const canvas = page.locator(`${first} canvas`).first();
  const ratio = () =>
    canvas.evaluate((canvas: HTMLCanvasElement) => canvas.width / canvas.clientWidth);
  const screen = { width: 1280, height: 720, deviceScaleFactor: 2, mobile: false };
  await session.send("Emulation.setDeviceMetricsOverride", screen);
  await expect.poll(ratio).toBeCloseTo(2, 2);
  await session.send("Emulation.clearDeviceMetricsOverride");
  await expect.poll(ratio).toBeCloseTo(1, 2);
});

test("the grid follows the size of its place, and keeps its picture without an engine", async ({
  page,
}) => {
  await openStory(page);
  const canvas = page.locator(`${first} canvas`).first();
  const resize = async (width: number, height: number) => {
    await page.evaluate(
      ([width, height]) => {
        const host = document.querySelector<HTMLElement>("#first")!;
        host.style.width = `${width}px`;
        host.style.height = `${height}px`;
      },
      [width, height],
    );
    await nextFrame(page);
    await nextFrame(page);
  };
  for (const [width, height] of [
    [700, 500],
    [320, 180],
  ] as const) {
    await resize(width, height);
    const box = (await canvas.boundingBox())!;
    expect([box.width, box.height]).toEqual([width, height]);
    const followed = await pictureOf(page, first);
    await page.evaluate(async () => {
      await firstLook!.first.show(firstLook!.other);
      await firstLook!.first.show(firstLook!.workbook);
    });
    await nextFrame(page);
    expect(await pictureOf(page, first)).toBe(followed);
  }

  await pressCell(page, "A5");
  await page.evaluate(() => {
    firstLook!.workbook.holdEngine();
    firstLook!.workbook.stopEngine();
  });
  await resize(600, 400);
  expect((await canvas.boundingBox())!.width).toBe(320);
  await page.evaluate(() => firstLook!.workbook.releaseEngine());
  await expect.poll(async () => (await canvas.boundingBox())!.width).toBe(600);
});

test("Alt+Enter writes a new line, and the field grows over the next cells", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.keyboard.type("one");
  const field = page.locator(`${first} textarea`);
  await nextFrame(page);
  const small = (await field.boundingBox())!;
  await page.keyboard.press("Alt+Enter");
  await page.keyboard.type("a second line that is much wider than its cell");
  await nextFrame(page);
  const grown = (await field.boundingBox())!;
  expect(grown.height).toBeGreaterThan(small.height);
  expect(grown.width).toBeGreaterThan(small.width);
  expect(await field.evaluate((area) => area.scrollWidth <= area.clientWidth)).toBe(true);

  await page.keyboard.press("Enter");
  await expect
    .poll(() => cellText(page, "D5"))
    .toBe("one\na second line that is much wider than its cell");
  await nextFrame(page);
  expect((await field.boundingBox())!.width).toBe(small.width);
});

test("Ctrl++ and Ctrl+- insert and delete whole lines at once, and ask for cells", async ({
  page,
}) => {
  await openStory(page);
  const texts = (...cells: string[]) => Promise.all(cells.map((cell) => cellText(page, cell)));
  await pressCell(page, "D5");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+Space");
  await page.keyboard.press("ControlOrMeta++");
  await expect.poll(() => texts("D5", "D6", "D7")).toEqual(["", "", "503"]);
  expect((await selected(page))[0]).toBe("5:6");
  // Again at once: one's own insert is no reason to choose anew.
  await page.keyboard.press("ControlOrMeta+-");
  await expect.poll(() => texts("D5", "D6", "D7")).toEqual(["503", "603", "703"]);
  await expect(page.locator(first).getByRole("status")).toBeEmpty();

  const question = page.getByRole("dialog");
  await pressCell(page, "D5");
  await page.keyboard.press("ControlOrMeta++");
  await expect(question.getByLabel("Shift cells right")).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(question).toHaveCount(0);
  expect(await cellText(page, "D5")).toBe("503");

  await page.keyboard.press("ControlOrMeta++");
  await page.keyboard.press("Enter");
  await expect.poll(() => texts("D5", "E5", "D6")).toEqual(["", "503", "603"]);
  await page.keyboard.press("ControlOrMeta+-");
  await page.keyboard.press("Enter");
  await expect.poll(() => texts("D5", "E5")).toEqual(["503", "504"]);

  await pressCell(page, "D8", ["ControlOrMeta"]);
  await page.keyboard.press("ControlOrMeta+-");
  await question.getByLabel("Entire row").check();
  await question.getByRole("button", { name: "OK" }).click();
  await expect.poll(() => texts("D5", "D6", "D7")).toEqual(["603", "703", "903"]);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => texts("D5", "D8")).toEqual(["503", "803"]);

  await pressCell(page, "D5");
  await page.keyboard.press("Control+Space");
  await page.keyboard.press("ControlOrMeta+-");
  await expect.poll(() => texts("D5", "D8")).toEqual(["504", "804"]);
  await expect(question).toHaveCount(0);
});

test("an open question goes away with its workbook, and nothing is deleted", async ({ page }) => {
  await openStory(page);
  const question = page.getByRole("dialog");
  await pressCell(page, "D5");
  await page.keyboard.press("ControlOrMeta+-");
  await expect(question).toBeVisible();
  await page.evaluate(() => firstLook!.first.show(firstLook!.other));
  await expect(question).toHaveCount(0);

  await page.evaluate(() => firstLook!.first.show(firstLook!.workbook));
  expect(await cellText(page, "D5")).toBe("503");
  await pressCell(page, "D5");
  await page.keyboard.press("ControlOrMeta+-");
  await expect(question).toBeVisible();
  await page.evaluate(() => firstLook!.first.close());
  await expect(question).toHaveCount(0);
});

test("a long open text goes on in the next line at the grid's right edge", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "F3");
  await nextFrame(page);
  const grid = (await page.locator(first).boundingBox())!;
  const field = page.locator(`${first} textarea`);
  const left = (await field.boundingBox())!.x;
  const sizes: number[] = [];
  for (let turn = 0; turn < 3; turn += 1) {
    await field.pressSequentially("many words that need more room ".repeat(12));
    await nextFrame(page);
    const box = (await field.boundingBox())!;
    expect(box.x).toBe(left);
    expect(box.x + box.width).toBeLessThanOrEqual(grid.x + grid.width);
    expect(await field.evaluate((area) => area.scrollWidth <= area.clientWidth)).toBe(true);
    sizes.push(box.height);
  }
  expect(sizes).toEqual(sizes.toSorted((a, b) => a - b));
  expect(sizes[2]).toBeGreaterThan(sizes[0]!);
});

test("Ctrl+Z in an open text never goes into another field of the page", async ({ page }) => {
  await openStory(page);
  const other = page.getByLabel("Text to copy");
  await other.fill("");
  await other.pressSequentially("mine");
  await pressCell(page, "D5");
  await page.keyboard.type("=1+");
  await page.keyboard.press("Enter");
  const field = page.locator(`${first} textarea`);
  await expect(page.locator(first).getByRole("status")).not.toBeEmpty();
  for (let turn = 0; turn < 3; turn += 1) await page.keyboard.press("ControlOrMeta+z");
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("=1+");
  await expect(other).toHaveValue("mine");
});

test("redo in an open text never goes into another field of the page", async ({ page }) => {
  await openStory(page);
  const other = page.getByLabel("Text to copy");
  await other.fill("");
  await pressCell(page, "D5");
  await page.keyboard.type("=1+");
  await page.keyboard.press("Enter");
  await expect(page.locator(first).getByRole("status")).not.toBeEmpty();
  await other.pressSequentially("mine");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(other).toHaveValue("");

  const field = page.locator(`${first} textarea`);
  await field.click();
  await page.keyboard.press("ControlOrMeta+Shift+z");
  await page.keyboard.press("ControlOrMeta+y");
  await expect(field).toHaveValue("=1+");
  await expect(other).toHaveValue("");
});

test("Ctrl+Z brings back a text that was deleted in the open field", async ({
  page,
  browserName,
}) => {
  test.skip(
    browserName === "webkit",
    "Playwright's WebKit undoes all typing of the page in one step",
  );
  await openStory(page);
  await pressCell(page, "D5");
  const field = page.locator(`${first} textarea`);
  await page.keyboard.type("abc");
  await field.evaluate((area: HTMLTextAreaElement) => area.select());
  await page.keyboard.press("Backspace");
  await expect(field).toHaveValue("");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(field).toHaveValue("abc");
});

test("an arrow into tall merged cells shows their first row, as recorded in Excel", async ({
  page,
}) => {
  await openStory(page);
  await mergeCells(page, "B2:D30");
  await page.locator(first).hover({ position: placeOf("F5") });
  await page.mouse.wheel(0, 9 * ROW_HEIGHT);
  await nextFrame(page);
  await pressCell(page, "E6");
  await page.keyboard.press("ArrowLeft");
  expect(await selected(page)).toEqual(["B2:D30", "B2"]);
  await nextFrame(page);
  await pressCell(page, "F1");
  expect(await selected(page)).toEqual(["F2", "F2"]);
});

test("typing into a merged cell goes into its first cell, and the field covers it", async ({
  page,
}) => {
  await openStory(page);
  await mergeCells(page);
  await pressCell(page, "D5");
  await page.keyboard.type("all");
  await nextFrame(page);
  const field = (await page.locator(`${first} textarea`).boundingBox())!;
  expect([field.width, field.height]).toEqual([2 * COLUMN_WIDTH, 3 * ROW_HEIGHT]);
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "C3")).toBe("all");
  expect(await selected(page)).toEqual(["C6", "C6"]);
});

for (const [area, pressed, [right, down]] of [
  ["A7:C9", "A8", [4 * COLUMN_WIDTH, 0]],
  ["E1:F6", "E1", [0, 9 * ROW_HEIGHT]],
  ["A1:C6", "A1", [4 * COLUMN_WIDTH, 9 * ROW_HEIGHT]],
  ["A1:C6", "A1", [30, 30]],
] as const) {
  test(`a text waits in ${area} as it stands there afterwards, scrolled by ${right},${down}`, async ({
    page,
  }) => {
    await openStory(page, "?frozen");
    await mergeCells(page, area);
    await page.evaluate(async (area) => {
      const style = { fill: { solid: "#cfe2ff" as const } };
      await firstLook!.workbook.edit([{ action: "setCellStyle", target: `Data!${area}`, style }], {
        onRefusedCell: "skip",
      });
    }, area);
    await page.locator(first).hover({ position: placeOf("G9") });
    await page.mouse.wheel(right, down);
    await nextFrame(page);

    await pressCell(page, pressed);
    await page.keyboard.type("waits");
    await nextFrame(page);
    const field = (await page.locator(`${first} textarea`).boundingBox())!;
    expect(field.width).toBeGreaterThanOrEqual(COLUMN_WIDTH);
    expect(field.height).toBeGreaterThanOrEqual(ROW_HEIGHT);

    await page.evaluate(() => firstLook!.workbook.holdAnswers());
    await page.keyboard.press("Enter");
    await nextFrame(page);
    const waiting = await page.locator(first).screenshot();
    await page.evaluate(() => firstLook!.workbook.releaseAnswers());
    await expect.poll(() => cellText(page, area.split(":")[0]!)).toBe("waits");
    await expect.poll(() => page.evaluate(() => firstLook!.state.sending.length)).toBe(0);
    await nextFrame(page);
    expect(waiting.equals(await page.locator(first).screenshot())).toBe(true);
  });
}

for (const [right, down, rows] of [
  [4 * COLUMN_WIDTH, 9 * ROW_HEIGHT, 2],
  [250, 0, 6],
] as const) {
  test(`the field covers what one sees of a merge that frozen lines cut, scrolled by ${right},${down}`, async ({
    page,
  }) => {
    await openStory(page, "?frozen");
    await mergeCells(page, "A1:C6", "J12:T90");
    await page.locator(first).hover({ position: placeOf("H9") });
    await page.mouse.wheel(right, down);
    await nextFrame(page);
    await pressCell(page, "M14");
    expect((await selected(page))[0]).toBe("J12:T90");

    await pressCell(page, "A1");
    await page.keyboard.type("Edit");
    await nextFrame(page);
    const field = (await page.locator(`${first} textarea`).boundingBox())!;
    expect([field.width, field.height]).toEqual([COLUMN_WIDTH, rows * ROW_HEIGHT]);
  });
}

for (const key of ["Delete", "ControlOrMeta+v", "ControlOrMeta+b"]) {
  test(`after a selected merge has moved away, ${key} asks for a new choice`, async ({ page }) => {
    await openStory(page);
    await copyText(page, "pasted");
    await mergeCells(page, "B7:E9");
    await pressCell(page, "C8");
    await page.evaluate(() =>
      firstLook!.workbook.edit([{ action: "insertCells", target: "Data!6:6" }]),
    );
    await nextFrame(page);
    const look = async () => {
      const cells = ["B7", "C7", "E7", "B8", "C8", "B10", "E10"];
      return Promise.all(
        cells.map(async (cell) => [await cellText(page, cell), await lookAt(page, cell)]),
      );
    };
    const before = await look();

    await page.keyboard.press(key);
    const notices = page.locator(first).getByRole("status");
    await expect(notices).toContainText("Select them again.");
    expect(await look()).toEqual(before);
  });
}

test("after an insert, one can scroll to the new last row, and a merge there is whole", async ({
  page,
}) => {
  await openStory(page, "?rows=300");
  await page.evaluate(async () => {
    firstLook!.workbook.merge("F299:H300");
    await firstLook!.workbook.edit([{ action: "insertCells", target: "Data!6:6" }]);
  });
  const grid = (await page.locator(first).boundingBox())!;
  await page.locator(first).hover({ position: placeOf("F5") });
  await page.mouse.wheel(0, 400 * ROW_HEIGHT);
  await nextFrame(page);
  const lastRow = { y: grid.height - ROW_HEIGHT / 2 };
  await page.locator(first).click({ position: { ...placeOf("A1"), ...lastRow } });
  expect(await selected(page)).toEqual(["A301", "A301"]);
  await page.locator(first).click({ position: { ...placeOf("F1"), ...lastRow } });
  expect(await selected(page)).toEqual(["F300:H301", "F300"]);

  await page.evaluate(() => firstLook!.workbook.undo());
  await nextFrame(page);
  await page.locator(first).click({ position: { ...placeOf("A1"), ...lastRow } });
  expect(await selected(page)).toEqual(["A300", "A300"]);
});

test("in a pressed row, typing goes into the first cell in sight", async ({ page }) => {
  await openStory(page);
  await page.locator(first).hover({ position: placeOf("B5") });
  await page.mouse.wheel(20 * COLUMN_WIDTH, 0);
  await nextFrame(page);
  await page.locator(first).click({ position: number(4) });
  expect(await selected(page)).toEqual(["5:5", "U5"]);
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "U5")).toBe("x");
  expect(await selected(page)).toEqual(["5:5", "V5"]);
});

test("whole rows and columns are selected by their headers and by keys", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "B8");
  await page.keyboard.type("ab");
  await drag(page, title(2), title(3));
  expect(await selected(page)).toEqual(["C:D", "C1"]);
  await expect.poll(() => cellText(page, "B8")).toBe("ab");

  await drag(page, number(5), number(3));
  expect(await selected(page)).toEqual(["4:6", "A6"]);

  await drag(page, placeOf("B2"), placeOf("C4"));
  await page.keyboard.press("ControlOrMeta+Space");
  expect(await selected(page)).toEqual(["B:C", "B2"]);
  await drag(page, placeOf("B2"), placeOf("C4"));
  await page.keyboard.press("Shift+Space");
  expect(await selected(page)).toEqual(["2:4", "B2"]);
  await page.keyboard.press("ControlOrMeta+a");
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

test("after a refused Ctrl+Enter, Enter goes into one cell only", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("D3"), placeOf("D5"));
  await page.keyboard.type("=SUM(");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(");
  await page.keyboard.type("1,2)");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D3")).toBe("3");
  expect([await cellText(page, "D4"), await cellText(page, "D5")]).toEqual(["403", "503"]);
});

test("the corner selects the sheet, also when the pointer moves a little", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "C5");
  await drag(page, { x: 20, y: 10 }, { x: 23, y: 12 });
  expect(await selected(page)).toEqual(["1:2000", "C5"]);
});

test("Shift and a header extend to whole lines", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "C3");
  await page.locator(first).click({ position: number(6), modifiers: ["Shift"] });
  expect(await selected(page)).toEqual(["3:7", "C3"]);
  await pressCell(page, "C3");
  await page.locator(first).click({ position: title(4), modifiers: ["Shift"] });
  expect(await selected(page)).toEqual(["C:E", "C3"]);
});

test("one sees the cell where one types, also in whole lines and after scrolling", async ({
  page,
}) => {
  await openStory(page);
  await page.locator(first).click({ position: title(2) });
  for (let count = 0; count < 60; count++) await page.keyboard.press("Enter");
  await nextFrame(page);
  expect(await selected(page)).toEqual(["C:C", "C61"]);
  expect(await isFieldInSight(page)).toBe(true);

  await page.mouse.wheel(0, 4000);
  await nextFrame(page);
  expect(await isFieldInSight(page)).toBe(false);
  await page.keyboard.type("x");
  await nextFrame(page);
  expect(await isFieldInSight(page)).toBe(true);
  await page.keyboard.press("Escape");

  await page.mouse.wheel(20 * COLUMN_WIDTH, 0);
  await nextFrame(page);
  await page.locator(first).click({ position: number(4) });
  await page.keyboard.type("x");
  await nextFrame(page);
  expect(await isFieldInSight(page)).toBe(true);
});

test("selecting by keys acts at once while a formula waits, and never over a newer press", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "D8");
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+Space");
  expect(await selected(page)).toEqual(["D:D", "D9"]);
  await page.keyboard.press("Delete");
  await page.keyboard.press("ControlOrMeta+a");
  await pressCell(page, "C3");
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());

  await expect.poll(() => cellText(page, "D7")).toBe("");
  expect([await cellText(page, "D8"), await cellText(page, "D10")]).toEqual(["", ""]);
  expect(await cellText(page, "C7")).toBe("Order 7");
  expect(await selected(page)).toEqual(["C3", "C3"]);
});

test("selecting by a command says so when a refused formula takes the selection back", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "B5");
  await page.keyboard.type("=SUM(");
  const status = await page.evaluate(async () => (await firstLook!.first.run("selectAll")).status);
  expect([status, ...(await selected(page))]).toEqual(["unchanged", "B5", "B5"]);
  await page.keyboard.press("Escape");
  const again = await page.evaluate(async () => (await firstLook!.first.run("selectAll")).status);
  expect([again, ...(await selected(page))]).toEqual(["changed", "A1:T2000", "B5"]);
});

test("after cells have moved, a selection has to be made anew before something is done to it", async ({
  page,
}) => {
  await openStory(page);
  await copyText(page, "pasted");
  await pressCell(page, "D5");
  await page.evaluate(() =>
    firstLook!.workbook.edit([{ action: "insertCells", target: "Data!4:4" }]),
  );
  expect(await cellText(page, "D6")).toBe("503");
  const notices = page.locator(first).getByRole("status");

  await page.keyboard.press("Delete");
  await expect(notices).toContainText("Select them again.");
  await page.keyboard.press("ControlOrMeta+v");
  await expect(notices.locator("p")).toHaveCount(2);
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await expect(notices).toContainText("“x” was not entered, because its cell may be another one");
  expect(await cellText(page, "D5")).toBe("403");

  await pressCell(page, "D6");
  await page.keyboard.press("Delete");
  await expect.poll(() => cellText(page, "D6")).toBe("");
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => cellText(page, "D6")).toBe("503");
  await page.keyboard.press("Delete");
  await expect.poll(() => cellText(page, "D6")).toBe("");
});

const mergedTexts = async (page: Page): Promise<string[]> => [
  await cellText(page, "C3"),
  await cellText(page, "D4"),
];

for (const act of ["x and Enter", "x and Ctrl+Enter", "Delete", "a paste"]) {
  test(`after a merge came under the selected cell, ${act} writes nothing unseen`, async ({
    page,
  }) => {
    await openStory(page);
    await copyText(page, "pasted");
    await pressCell(page, "D4");
    await mergeCells(page);

    if (act.startsWith("x")) await page.keyboard.type("x");
    if (act === "x and Enter") await page.keyboard.press("Enter");
    if (act === "x and Ctrl+Enter") await page.keyboard.press("ControlOrMeta+Enter");
    if (act === "Delete") await page.keyboard.press("Delete");
    if (act === "a paste") await page.keyboard.press("ControlOrMeta+v");
    const notices = page.locator(first).getByRole("status");
    await expect(notices).toContainText(
      act.startsWith("x") ? "its cell may be another one" : "Select them again.",
    );
    expect(await mergedTexts(page)).toEqual(["Order 3", "403"]);

    if (act.startsWith("x")) {
      await pressCell(page, "D4");
      await notices.getByRole("button", { name: "Enter in the selected cell" }).click();
      await page.keyboard.press("Enter");
      await expect.poll(() => mergedTexts(page)).toEqual(["x", "403"]);
    }
  });
}

test("a text stays open when its cell gets merged, and is offered again after Enter", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "D4");
  await page.keyboard.type("half");
  await mergeCells(page);
  expect(await page.evaluate(() => firstLook!.state.draft?.text)).toBe("half");

  await page.keyboard.press("Enter");
  const notices = page.locator(first).getByRole("status");
  await expect(notices).toContainText("“half” was not entered, because its cell may be another");
  expect(await mergedTexts(page)).toEqual(["Order 3", "403"]);
});

test("a text that waits behind a formula isn't written under a merge that came meanwhile", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "D3");
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await page.keyboard.type("later");
  await page.keyboard.press("Enter");
  await page.evaluate(() => {
    firstLook!.workbook.merge("C4:D5");
    void firstLook!.workbook.edit([{ action: "writeCells", target: "Data!CV2000", values: 1 }]);
    firstLook!.workbook.releaseAnswers();
  });
  const notices = page.locator(first).getByRole("status");
  await expect(notices).toContainText("“later” was not entered, because its cell may be another");
  expect(await cellText(page, "D4")).toBe("403");
});

test("a press on a cell whose merge isn't drawn yet writes nothing into another cell", async ({
  page,
}) => {
  await openStory(page);
  await holdFrames(page);
  await page.evaluate(async () => {
    firstLook!.workbook.merge("C3:D5");
    await firstLook!.workbook.edit([{ action: "writeCells", target: "Data!CV2000", values: 1 }]);
  });
  await pressCell(page, "D4");
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await page.evaluate(() => Reflect.get(globalThis, "release")());
  const notices = page.locator(first).getByRole("status");
  await expect(notices).toContainText("“x” was not entered, because its cell may be another");
  expect(await mergedTexts(page)).toEqual(["Order 3", "403"]);
});

for (const text of ["x", "=1+1"]) {
  test(`a merge across the edge of an area refuses ${text} for all of it, and says why`, async ({
    page,
  }) => {
    await openStory(page);
    await drag(page, placeOf("B6"), placeOf("D4"));
    await mergeCells(page);
    await page.keyboard.type(text);
    await page.keyboard.press("ControlOrMeta+Enter");
    const notices = page.locator(first).getByRole("status");
    await expect(notices).toContainText(
      `“${text}” was not entered, because its cell may be another`,
    );
    await expect(notices).not.toContainText("version");
    expect([...(await mergedTexts(page)), await cellText(page, "B6")]).toEqual([
      "Order 3",
      "403",
      "601",
    ]);
  });
}

test("a merge somewhere else asks nobody to choose anew", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "G9");
  await mergeCells(page);
  await page.keyboard.press("Delete");
  await expect.poll(() => cellText(page, "G9")).toBe("");
});

/** As in Excel's recording: a block, a cell that touches it at a corner, and one that's alone. */
for (const [corner, region] of [
  ["", "J10:L14"],
  ["M15", "J10:N16"],
] as const) {
  test(`Ctrl+A selects the block, and then the sheet${corner && `, with ${corner} filled`}`, async ({
    page,
  }) => {
    await openStory(page);
    await page.evaluate(async (corner) => {
      const { workbook } = firstLook!;
      await workbook.edit([{ action: "clearCells", target: "Data!F1:T2000", parts: ["content"] }]);
      const filled = `Data!J10:L14,N16${corner && `,${corner}`}`;
      await workbook.edit([{ action: "enterText", target: filled, text: "1" }]);
    }, corner);

    await pressCell(page, "K12");
    await page.keyboard.press("ControlOrMeta+a");
    expect(await selected(page)).toEqual([region, "K12"]);
    await page.keyboard.press("ControlOrMeta+a");
    expect(await selected(page)).toEqual(["1:2000", "K12"]);

    for (const lonelyOrBeside of ["J20", "M12"]) {
      await pressCell(page, lonelyOrBeside);
      await page.keyboard.press("ControlOrMeta+a");
      expect(await selected(page)).toEqual(["1:2000", lonelyOrBeside]);
    }
    await page.locator(first).click({ position: number(11) });
    await page.keyboard.press("ControlOrMeta+a");
    expect(await selected(page)).toEqual(["1:2000", "A12"]);
  });
}

const insertAbove = (page: Page): Promise<unknown> =>
  page.evaluate(() => firstLook!.workbook.edit([{ action: "insertCells", target: "Data!4:4" }]));

for (const way of ["a held pointer", "Shift", "another area"]) {
  test(`a selection stays as old as its oldest part, extended with ${way}`, async ({ page }) => {
    await openStory(page);
    const box = (await page.locator(first).boundingBox())!;
    const from = placeOf("D5");
    await page.mouse.move(box.x + from.x, box.y + from.y);
    await page.mouse.down();
    if (way === "a held pointer") {
      await page.mouse.move(box.x + from.x, box.y + box.height + 40);
      await nextFrame(page);
    }
    await insertAbove(page);
    await nextFrame(page);
    const [before] = await selected(page);
    if (way === "a held pointer") {
      await expect.poll(async () => (await selected(page))[0]).not.toBe(before);
    }
    await page.mouse.up();
    if (way === "Shift") await page.keyboard.press("Shift+ArrowDown");
    if (way === "another area") await pressCell(page, "F8", ["ControlOrMeta"]);

    await page.keyboard.press("Delete");
    await expect(page.locator(first).getByRole("status")).toContainText("Select them again.");
    expect([await cellText(page, "D5"), await cellText(page, "D6")]).toEqual(["403", "503"]);
  });
}

test("a press chooses what the picture shows, also when the cells have moved already", async ({
  page,
}) => {
  await openStory(page);
  await holdFrames(page);
  await insertAbove(page);
  await pressCell(page, "D5");
  await page.keyboard.type("now");
  await page.keyboard.press("Enter");
  await page.evaluate(() => Reflect.get(globalThis, "release")());
  const notices = page.locator(first).getByRole("status");
  await expect(notices).toContainText("“now” was not entered, because its cell may be another");
  expect([await cellText(page, "D5"), await cellText(page, "D6")]).toEqual(["403", "503"]);

  await pressCell(page, "D6");
  await page.keyboard.type("then");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D6")).toBe("then");
});

for (const joined of ["completes", "permissions", "a sort"]) {
  test(`after an undo that moves cells, one has to choose anew: ${joined}`, async ({ page }) => {
    await openStory(page);
    await page.evaluate(async (joined) => {
      const { workbook } = firstLook!;
      const first = await workbook.edit([
        joined === "a sort"
          ? {
              action: "sortRows",
              target: "Data!A4:D6",
              keys: [{ column: "A", by: { value: {} }, isDescending: true }],
            }
          : { action: "insertCells", target: "Data!D4", shift: "down" },
      ]);
      const options =
        joined === "permissions" ? { permissions: ["r9"] } : { completes: first.version };
      await workbook.edit([{ action: "enterText", target: "Data!G1", text: "extra" }], options);
    }, joined);
    for (const step of ["undo", "redo"] as const) {
      await nextFrame(page);
      await pressCell(page, "D4");
      const status = await page.evaluate(
        async (step) => (await firstLook!.workbook[step]()).status,
        step,
      );
      // Rust refuses the redo after an edit with permissions, so nothing moves there.
      if (step === "redo" && joined === "permissions") {
        expect(status).toBe("refused");
        return;
      }
      expect(status).toBe("changed");
      await nextFrame(page);
      const shown = await cellText(page, "D4");
      await page.keyboard.press("Delete");
      const notices = page.locator(first).getByRole("status").locator("p");
      await expect(notices).toHaveCount(step === "undo" ? 1 : 2);
      expect(await cellText(page, "D4")).toBe(shown);
    }
  });
}

test("pasting and extending go by the area with the active cell", async ({ page }) => {
  await openStory(page);
  await copyText(page, "pasted");
  await pressCell(page, "A5");
  await pressCell(page, "D8", ["ControlOrMeta"]);
  await page.keyboard.press("Tab");
  expect(await selected(page)).toEqual(["A5,D8", "A5"]);
  await page.keyboard.press("ControlOrMeta+v");
  await expect.poll(() => cellText(page, "A5")).toBe("pasted");
  expect(await cellText(page, "D8")).toBe("803");

  await page.keyboard.press("Shift+ArrowRight");
  expect(await selected(page)).toEqual(["A5:B5,D8", "A5"]);
});

test("Enter and Tab reach every cell of areas that overlap", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("B5"), placeOf("D7"));
  await pressCell(page, "C6", ["ControlOrMeta"]);
  const wanted = ["B5", "B6", "B7", "C5", "C6", "C7", "D5", "D6", "D7"];
  for (const key of ["Enter", "Tab"]) {
    const seen = new Set<string>();
    for (let count = 0; count < 10; count++) {
      await page.keyboard.press(key);
      seen.add((await selected(page))[1]);
    }
    expect([...seen].toSorted()).toEqual(wanted);
  }
});

for (const [key, back] of [
  ["Tab", "Shift+Tab"],
  ["Enter", "Shift+Enter"],
] as const) {
  test(`${key} doesn't type twice into a cell of two areas`, async ({ page }) => {
    await openStory(page);
    const other = key === "Tab" ? "B5" : "A6";
    await drag(page, placeOf("A5"), placeOf(other));
    await pressCell(page, "A5", ["ControlOrMeta"]);
    for (const way of [key, back]) {
      await page.keyboard.type(`one ${way}`);
      await page.keyboard.press(way);
      await page.keyboard.type(`two ${way}`);
      await page.keyboard.press(way);
      await expect.poll(() => cellText(page, other)).toBe(`two ${way}`);
      expect(await cellText(page, "A5")).toBe(`one ${way}`);
    }
  });
}

for (const isPressedElsewhere of [false, true]) {
  test(`a refused text opens in the cell that was selected at the press: ${isPressedElsewhere}`, async ({
    page,
  }) => {
    await openStory(page);
    await pressCell(page, "D5");
    await page.keyboard.type("lost");
    await insertAbove(page);
    await page.keyboard.press("Enter");
    const button = page.getByRole("button", { name: "Enter in the selected cell" });
    await expect(button).toBeVisible();

    await pressCell(page, "E8");
    await page.evaluate(() => firstLook!.workbook.holdAnswers());
    await page.keyboard.type("draft");
    await button.click();
    if (isPressedElsewhere) await pressCell(page, "F10");
    await page.evaluate(() => firstLook!.workbook.releaseAnswers());
    await expect(page.locator(`${first} textarea`)).toHaveValue("lost");
    expect(await selected(page)).toEqual(["E8", "E8"]);
    expect(await cellText(page, "E8")).toBe("draft");
    await page.keyboard.press("Enter");
    await expect.poll(() => cellText(page, "E8")).toBe("lost");
    expect(await cellText(page, "E9")).toBe("804");
  });
}

test("the button of a refused text chooses its cell anew, also among several", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("D5"), placeOf("E7"));
  await page.keyboard.type("lost");
  await insertAbove(page);
  await page.keyboard.press("Enter");
  await nextFrame(page);
  const [, active] = await selected(page);
  await page.getByRole("button", { name: "Enter in the selected cell" }).click();
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, active)).toBe("lost");
  await expect(page.locator(first).getByRole("status").locator("p")).toHaveCount(0);
});

test("a refused formula ends a drag that began while it waited", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+)");
  await page.keyboard.press("Enter");
  const box = (await page.locator(first).boundingBox())!;
  const moveTo = ({ x, y }: { x: number; y: number }) => page.mouse.move(box.x + x, box.y + y);
  await moveTo(placeOf("F7"));
  await page.mouse.down();
  await moveTo(placeOf("G8"));
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect(page.locator(`${first} textarea`)).toHaveValue("=1+)");

  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("=2");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D5")).toBe("2");
  await moveTo(placeOf("H9"));
  expect(await selected(page)).toEqual(["D6", "D6"]);
  await page.mouse.up();
});

test("rows that cross a column become bold in one step", async ({ page }) => {
  await openStory(page);
  await page.locator(first).click({ position: title(2) });
  await page.locator(first).click({ position: number(5), modifiers: ["ControlOrMeta"] });
  expect(await selected(page)).toEqual(["C:C,6:6", "A6"]);
  await page.keyboard.press("ControlOrMeta+b");
  await expect.poll(async () => (await lookAt(page, "C6")).bold).toBe(true);
  expect([(await lookAt(page, "C9")).bold, (await lookAt(page, "F6")).bold]).toEqual([true, true]);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(async () => (await lookAt(page, "C6")).bold).toBeUndefined();
  expect((await lookAt(page, "C9")).bold).toBeUndefined();
});

test("a closing grid finishes its commands, and then takes no more", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "E5");
  const answers = await page.evaluate(async () => {
    const { first } = firstLook!;
    const before = [first.run("bold"), first.run("clearContents")];
    first.close();
    const after = first.run("undo");
    return (await Promise.all([...before, after])).map(({ status }) => status);
  });
  expect(answers).toEqual(["changed", "changed", "unchanged"]);
  expect([await cellText(page, "E5"), (await lookAt(page, "E5")).bold]).toEqual(["", true]);
});

test("a press goes by the picture that one sees, also right after the wheel", async ({ page }) => {
  await openStory(page);
  await page.locator(first).hover({ position: placeOf("C8") });
  await holdFrames(page);
  await page.mouse.wheel(0, 3 * ROW_HEIGHT);
  await expect.poll(() => page.evaluate(() => Reflect.get(globalThis, "held").length)).toBe(1);
  await page.mouse.down();
  await page.mouse.up();
  expect(await selected(page)).toEqual(["C8", "C8"]);
  await page.evaluate(() => Reflect.get(globalThis, "release")());
});

for (const ending of ["Escape", "a lost pointer"]) {
  test(`a drag ends with ${ending}, although the button is still down`, async ({ page }) => {
    await openStory(page);
    const box = (await page.locator(first).boundingBox())!;
    const from = placeOf("C4");
    await page.evaluate(() =>
      document.querySelector("#first")!.addEventListener("pointerdown", (event) => {
        Object.assign(globalThis, { pressedWith: Reflect.get(event, "pointerId") });
      }),
    );
    await page.mouse.move(box.x + from.x, box.y + from.y);
    await page.mouse.down();
    await page.mouse.move(box.x + from.x, box.y + box.height + 40);
    await nextFrame(page);
    if (ending === "Escape") await page.keyboard.press("Escape");
    else {
      await page.evaluate(() =>
        document
          .querySelector(".sheetwrite-grid")!
          .releasePointerCapture(Reflect.get(globalThis, "pressedWith")),
      );
      await page.mouse.move(box.x + from.x, box.y + box.height + 41);
    }
    await nextFrame(page);
    const before = await selected(page);
    for (let count = 0; count < 3; count++) await nextFrame(page);
    await page.mouse.move(box.x + from.x + COLUMN_WIDTH, box.y + from.y);
    await nextFrame(page);
    expect(await selected(page)).toEqual(before);
    await page.mouse.up();
  });
}

test("the field doesn't lie over frozen cells", async ({ page }) => {
  await openStory(page, "?frozen");
  await pressCell(page, "B3");
  await page.keyboard.type("under");
  await page.mouse.wheel(0, ROW_HEIGHT);
  await nextFrame(page);
  const box = (await page.locator(first).boundingBox())!;
  const { x, y } = placeOf("B2");
  const tag = await page.evaluate(
    ([left, top]) => document.elementFromPoint(left!, top!)?.tagName,
    [box.x + x, box.y + y],
  );
  expect(tag).toBe("CANVAS");
});

test("a text that waits for its answer has the look of its cell", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "E5");
  await page.evaluate(() => firstLook!.first.run("fillColor", "#ff0000"));
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("7");
  await page.keyboard.press("ArrowRight");
  await nextFrame(page);
  const { x, y } = placeOf("E5");
  const color = await page
    .locator(`${first} > canvas`)
    .nth(1)
    .evaluate(
      (canvas, [left, top]) => [
        ...(canvas as HTMLCanvasElement)
          .getContext("2d")!
          .getImageData(left! * devicePixelRatio, top! * devicePixelRatio, 1, 1).data,
      ],
      [x, y],
    );
  expect(color).toEqual([255, 0, 0, 255]);
});

test("a negative number has the color that its format gives it", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "E5");
  await page.keyboard.type("-5");
  await page.keyboard.press("ControlOrMeta+Enter");
  const colors = await page.evaluate(async () => {
    const seen: string[] = [];
    const { fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.fillText = function (...call) {
      if (call[0] === "5" && this.textAlign === "right") seen.push(String(this.fillStyle));
      fillText.apply(this, call);
    };
    await firstLook!.first.run("numberFormat", "0;[Red]0");
    await firstLook!.nextFrame();
    return seen;
  });
  expect(colors).toContain("#ff0000");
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

test("a grid that gets smaller under a held pointer doesn't go on selecting", async ({ page }) => {
  await openStory(page);
  await drag(page, placeOf("C3"), placeOf("F12"));
  await page.mouse.down();
  const box = (await page.locator(first).boundingBox())!;
  const to = placeOf("F20");
  await page.mouse.move(box.x + to.x, box.y + to.y);
  const before = await selected(page);
  await page.locator("#first").evaluate((host) => {
    host.style.height = "200px";
  });
  for (let frame = 0; frame < 5; frame++) await nextFrame(page);
  expect(await selected(page)).toEqual(before);
  await page.mouse.up();
});

test("a far key with Shift goes past merged cells on both sides of the active one", async ({
  page,
}) => {
  await openStory(page);
  await page.evaluate(() =>
    firstLook!.workbook.edit([{ action: "clearCells", target: "Data!D2:E12" }]),
  );
  await page.evaluate(() =>
    firstLook!.workbook.edit(
      ["E5", "E12"].map((cell) => ({
        action: "enterText" as const,
        target: `Data!${cell}`,
        text: "1",
      })),
    ),
  );
  await mergeCells(page, "D3:D7");
  await pressCell(page, "E4");
  await page.keyboard.press("Shift+ArrowLeft");
  expect(await selected(page)).toEqual(["D3:E7", "E4"]);
  await page.keyboard.press("ControlOrMeta+Shift+ArrowUp");
  expect(await selected(page)).toEqual(["D1:E7", "E4"]);
});

test("F2 and a double click open a cell with its text, and arrows move the caret", async ({
  page,
}) => {
  await openStory(page);
  const field = page.locator(`${first} textarea`);
  await pressCell(page, "C5");
  await page.keyboard.press("F2");
  await expect(field).toHaveValue("Order 5");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.type("1");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "C5")).toBe("Order 15");
  expect(await selected(page)).toEqual(["C6", "C6"]);

  // F2 once more gives the arrows back to the cells.
  await page.keyboard.type("new");
  await page.keyboard.press("F2");
  await page.keyboard.press("ArrowLeft");
  expect(await selected(page)).toEqual(["C6", "C6"]);
  await page.keyboard.press("F2");
  await page.keyboard.press("ArrowLeft");
  await expect.poll(() => cellText(page, "C6")).toBe("new");
  expect(await selected(page)).toEqual(["B6", "B6"]);

  await page.locator(first).dblclick({ position: placeOf("C8") });
  await expect(field).toHaveValue("Order 8");
  await page.keyboard.press("Escape");
  expect(await cellText(page, "C8")).toBe("Order 8");
  await page.keyboard.press("F2");
  await page.keyboard.press("Delete");
  await page.keyboard.press("Escape");

  // What was asked for before F2 is in its text.
  await page.keyboard.press("Delete");
  await page.keyboard.press("F2");
  await expect(field).toHaveClass(/is-typing/);
  await expect(field).toHaveValue("");
});

test("no key overtakes the text that F2 has asked for", async ({ page }) => {
  await openStory(page);
  const field = page.locator(`${first} textarea`);
  for (const key of ["9", "Backspace", "ArrowLeft", "text without a key"]) {
    await pressCell(page, "D5");
    await page.evaluate(() => firstLook!.workbook.holdAnswers());
    await page.keyboard.type("=1+1");
    await page.keyboard.press("Enter");
    await page.keyboard.press("F2");
    if (key.includes(" ")) await page.keyboard.insertText(key);
    else await page.keyboard.press(key);
    await expect(field).toHaveValue("");
    await page.keyboard.press("Enter");
    await page.evaluate(() => firstLook!.workbook.releaseAnswers());
    await expect(field).toHaveValue("603");
    await page.keyboard.press("Escape");
    expect([await cellText(page, "D6"), await cellText(page, "C6")]).toEqual(["603", "Order 6"]);
  }
});

test("a text that F2 has asked for doesn't come into another workbook", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D6");
  await page.evaluate(() => {
    const { workbook } = firstLook!;
    workbook.holdEngine();
    workbook.stopEngine();
    void workbook.edit([{ action: "clearCells", target: "Data!Z9" }]);
  });
  await page.keyboard.press("F2");
  await page.evaluate(() => firstLook!.first.show(firstLook!.other));
  await page.evaluate(() => firstLook!.workbook.releaseEngine());
  await expect.poll(() => page.evaluate(() => firstLook!.workbook.engineCount)).toBe(2);
  await nextFrame(page);
  await expect(page.locator(`${first} textarea`)).toHaveValue("");
  await page.keyboard.type("z");
  await expect(page.locator(`${first} textarea`)).toHaveValue("z");
});

test("a text that F2 has opened changes nothing when it is entered as it was", async ({ page }) => {
  await openStory(page);
  const version = () => page.evaluate(() => firstLook!.workbook.moment.version);
  await pressCell(page, "D5");
  await page.keyboard.type("=1/3");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D5")).toMatch(/^0\.33/);
  await pressCell(page, "D5");
  const before = await version();
  await page.keyboard.press("F2");
  await expect(page.locator(`${first} textarea`)).toHaveValue("=1/3");
  await page.keyboard.press("Enter");
  await nextFrame(page);
  expect(await version()).toBe(before);
  expect(await selected(page)).toEqual(["D6", "D6"]);

  // In a locked cell, too, so nothing is refused.
  await pressCell(page, "B3");
  await page.keyboard.press("F2");
  await expect(page.locator(`${first} textarea`)).toHaveValue("301");
  await page.keyboard.press("Enter");
  await nextFrame(page);
  await expect(page.locator(first).getByRole("status")).toBeEmpty();
});

test("a press ends what the End key has begun", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.keyboard.press("End");
  await pressCell(page, "B4");
  await page.keyboard.press("ArrowDown");
  expect(await selected(page)).toEqual(["B5", "B5"]);
});

test("a formula takes an area and whole columns that are pointed at", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D8");
  await page.keyboard.type("=SUM(");
  await drag(page, placeOf("A1"), placeOf("B2"));
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(A1:B2");
  await page.keyboard.type(",");
  await drag(page, title(0), title(1));
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(A1:B2,A:B");
});
