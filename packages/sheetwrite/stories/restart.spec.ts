import { expect, type Page, test } from "@playwright/test";

import { copyText, first, middleOf, nextFrame, openStory, ROW_HEIGHT, textAt } from "./story.js";

/** Cells are named as in Excel, such as `B8`. */
const placeOf = (cell: string) => middleOf(Number(cell.slice(1)) - 1, cell.charCodeAt(0) - 65);
const pressCell = (page: Page, cell: string) =>
  page.locator(first).click({ position: placeOf(cell) });
const cellText = (page: Page, cell: string) =>
  textAt(page, Number(cell.slice(1)) - 1, cell.charCodeAt(0) - 65);

const notices = (page: Page) => page.locator(first).getByRole("status");
const field = (page: Page) => page.locator(`${first} textarea`);
const engineCount = (page: Page) => page.evaluate(() => firstLook!.workbook.engineCount);

/** A change that is gone after the stop, so that the person has to be told. */
async function changeOnce(page: Page): Promise<void> {
  await pressCell(page, "G2");
  await page.keyboard.type("gone");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "G2")).toBe("gone");
}

const ONE_MISSING = "one change made after that is missing";

/** When the engine stops: each of them has been a fault of today's grid once. */
const moments: Record<string, (page: Page, act: () => Promise<void>) => Promise<void>> = {
  "before it, and is back": async (page, act) => {
    await page.evaluate(() => firstLook!.workbook.stopEngine());
    await page.mouse.wheel(0, ROW_HEIGHT);
    await expect.poll(() => engineCount(page)).toBe(2);
    await page.mouse.wheel(0, -ROW_HEIGHT);
    await nextFrame(page);
    await act();
  },
  "before it, and isn't back yet": async (page, act) => {
    await page.evaluate(() => {
      firstLook!.workbook.holdEngine();
      firstLook!.workbook.stopEngine();
    });
    await act();
    await nextFrame(page);
    await page.evaluate(() => firstLook!.workbook.releaseEngine());
  },
  "in it": async (page, act) => {
    await page.evaluate(() => firstLook!.workbook.stopEngine());
    await act();
  },
};

/** What is under way. Afterwards each text is in its cell, in the field or in a message. */
const acts: Record<string, { act: (page: Page) => Promise<void>; texts: readonly string[] }> = {
  "a typed text": {
    act: async (page) => {
      await page.keyboard.type("precious");
      await page.keyboard.press("Enter");
    },
    texts: ["precious"],
  },
  "a formula with two texts behind it": {
    act: async (page) => {
      await page.keyboard.type("=1+1");
      await page.keyboard.press("Enter");
      await page.keyboard.type("second");
      await page.keyboard.press("Enter");
      await page.keyboard.type("third");
      await page.keyboard.press("Enter");
    },
    texts: ["=1+1", "second", "third"],
  },
  "a half-typed text": {
    act: async (page) => {
      await page.keyboard.type("half");
    },
    texts: ["half"],
  },
};

const inField = (page: Page) => field(page).inputValue();

for (const [moment, stop] of Object.entries(moments)) {
  for (const [name, { act, texts }] of Object.entries(acts)) {
    test(`${name} isn't lost when the engine stops ${moment}`, async ({ page }) => {
      await openStory(page);
      await changeOnce(page);
      await pressCell(page, "D5");
      await nextFrame(page);

      await stop(page, () => act(page));
      await page.evaluate(() => firstLook!.workbook.edit([]));
      await expect.poll(() => engineCount(page)).toBe(2);
      await expect(notices(page)).toContainText(ONE_MISSING);
      await nextFrame(page);

      const cells = await Promise.all(["D5", "D6", "D7"].map((cell) => cellText(page, cell)));
      const told = await notices(page).innerText();
      const places = [...cells, await inField(page), told].join("\n");
      // A formula that was entered shows its result.
      for (const text of texts) {
        expect(places.includes(text) || (text === "=1+1" && cells.includes("2"))).toBe(true);
      }
      expect(await cellText(page, "G2")).toBe("Order 2");
    });
  }

  for (const key of ["Delete", "ControlOrMeta+b", "ControlOrMeta+v", "ControlOrMeta+z"]) {
    test(`${key} is made in the cells one sees or not at all when the engine stops ${moment}`, async ({
      page,
    }) => {
      await openStory(page);
      await copyText(page, "pasted");
      await changeOnce(page);
      await pressCell(page, "D5");
      await nextFrame(page);

      await stop(page, () => page.keyboard.press(key));
      await page.evaluate(() => firstLook!.workbook.edit([]));
      await expect.poll(() => engineCount(page)).toBe(2);
      await expect(notices(page)).toContainText(ONE_MISSING);
      await nextFrame(page);

      expect([await cellText(page, "D4"), await cellText(page, "D6")]).toEqual(["403", "603"]);
      if (moment !== "before it, and is back") expect(await cellText(page, "D5")).toBe("503");
    });
  }
}

test("scrolling and selecting go on over a stop, and nothing is said when nothing is missing", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "B2");
  await page.evaluate(() => {
    firstLook!.workbook.holdEngine();
    firstLook!.workbook.stopEngine();
  });
  await page.mouse.wheel(0, 3 * ROW_HEIGHT);
  await nextFrame(page);
  // One still sees the old picture, and presses in it.
  await pressCell(page, "C4");
  await page.keyboard.press("Shift+ArrowDown");
  expect(await page.evaluate(() => firstLook!.selected)).toEqual(["C4:C5", "C4"]);

  await page.evaluate(() => firstLook!.workbook.releaseEngine());
  await expect.poll(() => engineCount(page)).toBe(2);
  await page.mouse.wheel(0, 3 * ROW_HEIGHT);
  await nextFrame(page);
  await pressCell(page, "C4");
  expect(await page.evaluate(() => firstLook!.selected)).toEqual(["C7", "C7"]);
  await expect(notices(page)).toBeEmpty();
});

test("a refused formula stays in the open field over a stop, and can be corrected", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.keyboard.type("=1+");
  await page.keyboard.press("Enter");
  await expect(notices(page)).not.toBeEmpty();
  await page.evaluate(() => firstLook!.workbook.stopEngine());
  await page.evaluate(() => firstLook!.workbook.edit([]));
  await expect.poll(() => engineCount(page)).toBe(2);
  await nextFrame(page);

  expect(await inField(page)).toBe("=1+");
  await page.keyboard.type("1");
  await page.keyboard.press("Enter");
  // Cells chosen before the stop count as moved, so the text is opened again in the selected one.
  await page.getByRole("button", { name: "Enter in the selected cell" }).click();
  expect(await inField(page)).toBe("=1+1");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D5")).toBe("2");
});

test("a redo in which the engine stops isn't made, and nothing is left to redo", async ({
  page,
}) => {
  await openStory(page);
  await changeOnce(page);
  await page.evaluate(() => firstLook!.workbook.undo());
  const statuses = await page.evaluate(async () => {
    const { workbook } = firstLook!;
    workbook.stopEngine();
    return [(await workbook.redo()).status, (await workbook.redo()).status];
  });
  expect(statuses).toEqual(["refused", "unchanged"]);
  // The change was undone already, so nothing is missing.
  await expect(notices(page)).toBeEmpty();
  expect(await cellText(page, "G2")).toBe("Order 2");
});

test("an undo that needs a part of the engine which isn't loaded is a stop, and only one", async ({
  page,
}) => {
  await openStory(page);
  const undone = await page.evaluate(async () => {
    const { workbook } = firstLook!;
    await workbook.edit([{ action: "insertCells", target: "Data!2:3" }]);
    workbook.merge("C1:D4");
    return (await workbook.undo()).status;
  });
  expect(undone).toBe("refused");
  await expect(notices(page)).toContainText(ONE_MISSING);

  await pressCell(page, "D5");
  await page.keyboard.type("after");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D5")).toBe("after");
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => cellText(page, "D5")).toBe("503");
  expect(await engineCount(page)).toBe(2);
});

test("Ctrl+A and Ctrl+Space select without an engine, and Delete then changes nothing", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.evaluate(() => {
    firstLook!.workbook.holdEngine();
    firstLook!.workbook.stopEngine();
  });
  await page.mouse.wheel(0, ROW_HEIGHT);
  await nextFrame(page);
  await page.keyboard.press("Control+Space");
  const column = await page.evaluate(() => firstLook!.selected);
  await pressCell(page, "D5");
  await page.keyboard.press("ControlOrMeta+a");
  const all = await page.evaluate(() => firstLook!.selected);
  await page.keyboard.press("Delete");
  await page.evaluate(() => firstLook!.workbook.releaseEngine());
  await expect.poll(() => engineCount(page)).toBe(2);
  await page.evaluate(() => firstLook!.workbook.edit([]));
  await nextFrame(page);

  expect([column, all]).toEqual([
    ["D:D", "D5"],
    ["1:2000", "D5"],
  ]);
  expect(await cellText(page, "D5")).toBe("503");
  await expect(notices(page)).not.toBeEmpty();
});

test("both grids on a workbook go on, and the app's own listener can't prevent it", async ({
  page,
}) => {
  await openStory(page);
  const reported: string[] = [];
  page.on("pageerror", ({ message }) => reported.push(message));
  await page.evaluate(() => {
    firstLook!.workbook.subscribe(() => {
      throw new Error("the app's own");
    });
  });
  await changeOnce(page);
  await page.evaluate(() => firstLook!.workbook.stopEngine());
  await pressCell(page, "D5");
  await page.keyboard.press("Delete");
  await expect.poll(() => engineCount(page)).toBe(2);
  await pressCell(page, "D5");
  await page.keyboard.type("after");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D5")).toBe("after");

  await nextFrame(page);
  const [one, other] = await page.evaluate(() =>
    ["#first canvas", "#second canvas"].map((canvas) =>
      document.querySelector<HTMLCanvasElement>(canvas)!.toDataURL(),
    ),
  );
  expect(one).toBe(other);
  expect(reported.filter((message) => message === "the app's own").length).toBeGreaterThan(1);
});

test("an edit whose picture stops the engine doesn't stop the next one", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.evaluate(() => {
    const { workbook } = firstLook!;
    const stopOnce = workbook.subscribe(() => {
      stopOnce();
      workbook.stopEngine();
    });
  });
  await page.keyboard.type("bad");
  await page.keyboard.press("Enter");
  await expect(notices(page)).toContainText(ONE_MISSING);
  expect([await engineCount(page), await cellText(page, "D5")]).toEqual([2, "503"]);

  await pressCell(page, "D5");
  await page.keyboard.type("good");
  await page.keyboard.press("Enter");
  await expect.poll(() => cellText(page, "D5")).toBe("good");
  expect(await engineCount(page)).toBe(2);
});

test("Ctrl+Z and Ctrl+Y without a step of one's own do nothing and say nothing", async ({
  page,
}) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.keyboard.press("ControlOrMeta+z");
  const redone = await page.evaluate(async () => (await firstLook!.workbook.redo()).status);
  await nextFrame(page);
  expect(redone).toBe("unchanged");
  await expect(notices(page)).toBeEmpty();
  expect(await cellText(page, "D5")).toBe("503");

  await changeOnce(page);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => cellText(page, "G2")).toBe("Order 2");
  await page.keyboard.press("ControlOrMeta+z");
  await nextFrame(page);
  await expect(notices(page)).toBeEmpty();
  expect(await cellText(page, "D5")).toBe("503");
});

test("after two stops without a picture, one message says what is true now", async ({ page }) => {
  await openStory(page);
  await changeOnce(page);
  await page.evaluate(async () => {
    const { workbook } = firstLook!;
    let stops = 0;
    workbook.subscribe((reopened) => {
      if (!reopened || stops === 1) return;
      stops += 1;
      workbook.stopEngine();
    });
    workbook.stopEngine();
    await workbook.edit([]);
    await workbook.edit([]);
    await workbook.edit([]);
  });
  await expect.poll(() => engineCount(page)).toBe(3);
  await expect(notices(page).locator("p")).toHaveCount(1);
  await expect(notices(page)).toContainText(ONE_MISSING);

  await changeOnce(page);
  await page.evaluate(() => firstLook!.workbook.stopEngine());
  await page.evaluate(() => firstLook!.workbook.edit([]));
  await expect.poll(() => engineCount(page)).toBe(4);
  await expect(notices(page).locator("p")).toHaveCount(1);
  await expect(notices(page)).toContainText("2 changes made after that are missing");
});

test("a drag goes on over a stop", async ({ page }) => {
  await openStory(page);
  const box = (await page.locator(first).boundingBox())!;
  const moveTo = (cell: string) =>
    page.mouse.move(box.x + placeOf(cell).x, box.y + placeOf(cell).y, { steps: 2 });
  await moveTo("B4");
  await page.mouse.down();
  await moveTo("C5");
  await page.evaluate(() => {
    firstLook!.workbook.holdEngine();
    firstLook!.workbook.stopEngine();
  });
  await moveTo("D6");
  await page.evaluate(() => firstLook!.workbook.releaseEngine());
  await page.evaluate(() => firstLook!.workbook.edit([]));
  await moveTo("E7");
  await page.mouse.up();
  expect(await page.evaluate(() => firstLook!.selected)).toEqual(["B4:E7", "B4"]);
});

test("a Japanese word goes on over a stop", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium lets a test compose a word");
  await openStory(page);
  await pressCell(page, "D5");
  const session = await page.context().newCDPSession(page);
  await session.send("Input.imeSetComposition", {
    text: "にほ",
    selectionStart: 2,
    selectionEnd: 2,
  });
  await page.evaluate(() => firstLook!.workbook.stopEngine());
  await page.evaluate(() => firstLook!.workbook.edit([]));
  await expect.poll(() => engineCount(page)).toBe(2);
  await nextFrame(page);
  await session.send("Input.imeSetComposition", {
    text: "にほん",
    selectionStart: 3,
    selectionEnd: 3,
  });
  await session.send("Input.insertText", { text: "日本" });
  expect(await field(page).inputValue()).toBe("日本");
});

test("a grid that changes to another workbook loses no text over a stop", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.keyboard.type("precious");
  const status = await page.evaluate(async () => {
    const { workbook, other, first } = firstLook!;
    workbook.stopEngine();
    return (await first.show(other)).status;
  });
  expect(status).toBe("refused");
  await expect(notices(page)).toContainText("“precious” was not entered");
  expect(await page.evaluate(() => firstLook!.first.workbook === firstLook!.workbook)).toBe(true);
});

test("an app that edits while the workbook is being opened again gets one answer", async ({
  page,
}) => {
  await openStory(page);
  const answers = await page.evaluate(async () => {
    const { workbook } = firstLook!;
    const write = (target: string) =>
      workbook.edit([{ action: "writeCells", target: `Data!${target}`, values: 1 }]);
    workbook.holdEngine();
    workbook.stopEngine();
    const stopped = write("D5");
    const waiting = write("D6");
    setTimeout(() => workbook.releaseEngine(), 50);
    return [await stopped, await waiting].map(({ status }) => status);
  });
  expect(answers).toEqual(["refused", "changed"]);
  expect([await cellText(page, "D5"), await cellText(page, "D6")]).toEqual(["503", "1"]);
});

test("an engine that stops at every picture isn't opened for ever", async ({ page }) => {
  await openStory(page);
  await pressCell(page, "D5");
  await page.evaluate(() => {
    const { workbook } = firstLook!;
    const stopAgain = () => workbook.stopEngine();
    workbook.subscribe(stopAgain);
    workbook.stopEngine();
  });
  await page.mouse.wheel(0, ROW_HEIGHT);
  await expect(notices(page)).toContainText("can't be opened again");
  await nextFrame(page);
  await expect(notices(page).locator("p")).toHaveCount(1);
  const count = await engineCount(page);

  await pressCell(page, "D5");
  await page.keyboard.type("kept");
  await page.keyboard.press("Enter");
  await expect(notices(page)).toContainText("“kept” was not entered");
  expect(count).toBeLessThan(6);
  expect(await engineCount(page)).toBe(count);
});

test("a grid says so when it's given a workbook that can't be opened again", async ({ page }) => {
  await openStory(page);
  await page.evaluate(async () => {
    const { workbook, other, first } = firstLook!;
    await first.show(other);
    const stopAgain = workbook.subscribe(() => workbook.stopEngine());
    workbook.stopEngine();
    for (let turn = 0; turn < 20; turn += 1) await workbook.edit([]);
    stopAgain();
    await first.show(workbook);
  });
  await expect(notices(page)).toContainText("can't be opened again");
});

test("a workbook that is closed while its engine is opened again leaves none behind", async ({
  page,
}) => {
  await openStory(page);
  const status = await page.evaluate(async () => {
    const { workbook, other, first } = firstLook!;
    await first.show(other);
    workbook.holdEngine();
    workbook.stopEngine();
    const stopped = workbook.edit([{ action: "writeCells", target: "Data!D5", values: 1 }]);
    const closed = workbook.close();
    workbook.releaseEngine();
    await closed;
    return (await stopped).status;
  });
  expect(status).toBe("refused");
});
