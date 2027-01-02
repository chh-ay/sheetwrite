import { expect, test } from "@playwright/test";

import {
  COLUMN_WIDTH,
  copyText,
  first,
  middleOf,
  nextFrame,
  NUMBER_WIDTH,
  openStory,
  pictureOf,
  press,
  ROW_HEIGHT,
  second,
  textAt,
  TITLE_HEIGHT,
} from "./story.js";

test("workbooks that open at the same moment load the engine once", async ({ page }) => {
  const loaded: string[] = [];
  page.on("request", (request) => loaded.push(new URL(request.url()).pathname));
  await openStory(page);
  expect(loaded.filter((path) => path.endsWith("wasm_bg.wasm"))).toHaveLength(1);
});

test("a refused entry can be edited again, and the one typed after it is entered", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 2, 1);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("5");
  await page.keyboard.press("Enter");
  await page.keyboard.type("6");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => firstLook!.state.sending.map(({ text }) => text))).toEqual([
    "5",
    "6",
  ]);

  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect(page.locator(first).getByRole("status")).toContainText("“5” was not entered.");
  expect(await textAt(page, 2, 1)).toBe("301");
  expect(await textAt(page, 3, 1)).toBe("6");
  expect(await page.evaluate(() => firstLook!.state.sending.length)).toBe(0);

  await page.keyboard.type("7");
  await expect(page.locator(`${first} textarea`)).toHaveValue("7");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Edit again" }).click();
  await expect(page.locator(`${first} textarea`)).toHaveValue("5");
  expect(await page.evaluate(() => firstLook!.state.draft?.cell)).toEqual({ row: 2, column: 1 });
});

const moves = {
  "a row is inserted above it": { action: "insertCells", target: "Data!1:1" },
  "the rows are sorted": {
    action: "sortRows",
    // Without row 3, whose locked cell would refuse the sort.
    target: "Data!A4:T20",
    keys: [{ column: "A", by: { value: {} }, isDescending: true }],
  },
} as const;
for (const [what, move] of Object.entries(moves)) {
  test(`a typed formula is kept and not written when ${what}`, async ({ page }) => {
    await openStory(page);
    await press(page, first, 5, 3);
    await page.keyboard.type("=A1*2");
    await page.evaluate((edit) => firstLook!.workbook.edit([edit]), move);
    const before = await page.evaluate(() =>
      Array.from({ length: 21 }, (_, row) => firstLook!.textAt(row, 3)),
    );

    await page.keyboard.press("Enter");
    const notice = page.locator(first).getByRole("status");
    await expect(notice).toContainText(
      "“=A1*2” was not entered, because its cell may be another one",
    );
    expect(
      await page.evaluate(() => Array.from({ length: 21 }, (_, row) => firstLook!.textAt(row, 3))),
    ).toEqual(before);

    await press(page, first, 8, 3);
    await page.getByRole("button", { name: "Enter in the selected cell" }).click();
    await page.keyboard.press("Enter");
    await expect.poll(() => textAt(page, 8, 3)).toBe(String(Number(await textAt(page, 0, 0)) * 2));
  });
}

test("a formula whose answer comes late is made once", async ({ page }) => {
  await openStory(page);
  await press(page, first, 5, 3);
  await page.evaluate(() => {
    const { workbook } = firstLook!;
    workbook.holdAnswers();
    let changeCount = 0;
    workbook.subscribe(() => Object.assign(globalThis, { changeCount: ++changeCount }));
  });
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await expect.poll(() => textAt(page, 5, 3)).toBe("2");
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect.poll(() => page.evaluate(() => firstLook!.state.draft)).toBeNull();
  expect(await page.evaluate(() => Reflect.get(globalThis, "changeCount"))).toBe(1);
});

test("what is typed in any way while a formula waits goes into the next cells", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 5, 3);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await page.keyboard.type("89");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Tab");
  await page.keyboard.insertText("dictated");
  await press(page, first, 9, 9);
  await page.keyboard.type("last");

  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect.poll(() => textAt(page, 6, 4)).toBe("dictated");
  expect(await textAt(page, 6, 3)).toBe("8");
  expect(await page.evaluate(() => firstLook!.state.draft)).toMatchObject({
    text: "last",
    cell: { row: 9, column: 9 },
  });
});

test("a refused formula keeps its text when a cell is pointed at next", async ({ page }) => {
  await openStory(page);
  await press(page, first, 2, 1);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=12345+67");
  await page.keyboard.press("Enter");
  await page.keyboard.type("=");
  await press(page, first, 4, 3);
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect(page.locator(`${first} textarea`)).toHaveValue("=12345+67");

  await press(page, first, 7, 4);
  const notices = page.locator(first).getByRole("status");
  await expect(notices).toContainText("B3 is in a protected range");
  await expect(page.locator(`${first} textarea`)).toHaveValue("=12345+67");
});

test("a paste and an undo keep their place among what is typed while a formula waits", async ({
  page,
}) => {
  await openStory(page);
  await copyText(page, "pasted");
  await press(page, first, 5, 3);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+v");
  await page.keyboard.type("newer");
  await page.keyboard.press("Enter");
  await page.keyboard.type("undone");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+z");

  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect.poll(() => textAt(page, 6, 3)).toBe("newer");
  await expect.poll(() => textAt(page, 7, 3)).toBe("803");
  expect(await textAt(page, 5, 3)).toBe("2");
});

test("what was typed for a cell doesn't go into another one that took its place", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 5, 3);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await page.keyboard.type("9001");
  await page.keyboard.press("Enter");
  await page.keyboard.type("9002");
  await page.evaluate(() => {
    void firstLook!.workbook.edit([{ action: "insertCells", target: "Data!1:1" }]);
    firstLook!.workbook.releaseAnswers();
  });
  await expect.poll(() => page.evaluate(() => firstLook!.state.next)).toBeNull();
  await page.keyboard.press("Enter");

  await expect(page.locator(first).getByRole("status")).toContainText("“9002” was not entered");
  await expect(page.locator(first).getByRole("status")).toContainText("“9001” was not entered");
  expect(await textAt(page, 6, 3)).toBe("2");
  expect(await textAt(page, 7, 3)).toBe("703");
});

test("Tab and Enter show the cells in which the texts then stand", async ({ page }) => {
  await openStory(page);
  await press(page, first, 5, 3);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+1");
  await page.keyboard.press("Tab");
  await page.keyboard.type("9");
  await page.keyboard.press("Enter");
  await page.keyboard.type("8");
  await expect(page.locator(`${first} textarea`)).toHaveAccessibleName("Cell D7");

  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect.poll(() => textAt(page, 5, 4)).toBe("9");
  expect(await page.evaluate(() => firstLook!.state.draft?.cell)).toEqual({ row: 6, column: 3 });
});

test("after a refused formula, the text typed behind it is offered", async ({ page }) => {
  await openStory(page);
  await press(page, first, 5, 3);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+");
  await page.keyboard.press("Enter");
  await page.keyboard.type("kept");
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect(page.locator(`${first} textarea`)).toHaveValue("=1+");
  await expect(page.locator(first).getByRole("status")).toContainText("“kept” was not entered");
});

test("a word of an input method is finished before the field changes", async ({
  page,
  browserName,
}) => {
  test.skip(browserName !== "chromium", "Only Chromium lets a test compose a word.");
  await openStory(page);
  const session = await page.context().newCDPSession(page);
  const word = { text: "にほ", selectionStart: 2, selectionEnd: 2 };

  await press(page, first, 5, 3);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+)");
  await page.keyboard.press("Enter");
  await session.send("Input.imeSetComposition", word);
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await nextFrame(page);
  await session.send("Input.insertText", { text: "日本" });
  await expect(page.locator(first).getByRole("status")).toContainText("“日本” was not entered");
  await expect(page.locator(`${first} textarea`)).toHaveValue("=1+)");

  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Dismiss" }).click();
  await session.send("Input.imeSetComposition", word);
  await press(page, first, 8, 8);
  await expect.poll(() => textAt(page, 5, 3)).toBe("にほ");
  expect(await page.evaluate(() => firstLook!.state.draft)).toBeNull();

  await press(page, first, 5, 3);
  await session.send("Input.imeSetComposition", word);
  const shown = page.evaluate(async () => {
    const { status } = await firstLook!.first.show(firstLook!.other);
    return status;
  });
  await session.send("Input.insertText", { text: "日本" });
  expect(await shown).toBe("changed");
  expect(await textAt(page, 5, 3)).toBe("日本");
  expect(await page.evaluate(() => firstLook!.state.draft)).toBeNull();
});

test("a press selects its cell at once, before the text is answered", async ({ page }) => {
  await openStory(page);
  await press(page, first, 8, 1);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("ab");
  await press(page, first, 5, 3);
  await page.keyboard.type("cd");
  await page.keyboard.press("Enter");
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  await expect.poll(() => textAt(page, 5, 3)).toBe("cd");
  expect(await textAt(page, 8, 1)).toBe("ab");
});

test("editing a refused text again keeps the text that is open, and its own cell", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 2, 1);
  await page.keyboard.type("42");
  await page.keyboard.press("Enter");
  const editAgain = page.getByRole("button", { name: "Edit again" });
  await expect(editAgain).toBeVisible();

  await page.keyboard.type("open");
  await editAgain.click();
  await expect(page.locator(`${first} textarea`)).toHaveValue("42");
  expect(await textAt(page, 3, 1)).toBe("open");

  await page.keyboard.press("Enter");
  await expect(editAgain).toBeVisible();
  await page.evaluate(() =>
    firstLook!.workbook.edit([{ action: "insertCells", target: "Data!1:1" }]),
  );
  await expect(editAgain).toHaveCount(0);
  await press(page, first, 8, 8);
  await page.getByRole("button", { name: "Enter in the selected cell" }).click();
  await page.keyboard.press("Enter");
  await expect.poll(() => textAt(page, 8, 8)).toBe("42");
  expect(await textAt(page, 2, 1)).toBe("201");
});

test("Tab, Tab, Enter goes back to the first column, and Escape, Tab leaves the grid", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 4, 0);
  for (const key of ["a", "Tab", "b", "Tab", "c", "Enter"]) await page.keyboard.press(key);
  const activeCell = (): Promise<unknown> =>
    page.evaluate(() => firstLook!.state.selection.activeCell);
  expect(await activeCell()).toEqual({ row: 5, column: 0 });

  await page.keyboard.type("d");
  await page.keyboard.press("ArrowRight");
  expect(await activeCell()).toEqual({ row: 5, column: 1 });
  expect(await textAt(page, 5, 0)).toBe("d");

  await page.keyboard.press("Escape");
  await page.keyboard.press("Tab");
  await expect(page.locator(`${first} textarea`)).not.toBeFocused();
});

test("a text and a formula stay when the workbook throws", async ({ page }) => {
  await openStory(page);
  await page.evaluate(() =>
    Object.assign(firstLook!.workbook, { editInTurn: () => Promise.reject(new Error("Stopped")) }),
  );
  await press(page, first, 5, 3);
  await page.keyboard.type("5");
  await page.keyboard.press("Enter");
  await expect(page.locator("#first")).toContainText("“5” was not entered.");

  await page.keyboard.type("=1+1");
  await page.keyboard.press("Enter");
  await expect(page.locator("#first")).toContainText("The change did not finish.");
  await expect(page.locator(`${first} textarea`)).toHaveValue("=1+1");
});

test("a listener of the app that throws doesn't turn a made edit into a failed one", async ({
  page,
}) => {
  await openStory(page);
  const status = await page.evaluate(async () => {
    firstLook!.workbook.subscribe(() => {
      throw new Error("The app's own fault.");
    });
    return (
      await firstLook!.workbook.edit([
        { action: "writeCells", target: "Data!A1", values: "\uFEFFa" },
      ])
    ).status;
  });
  expect(status).toBe("changed");
  expect(await textAt(page, 0, 0)).toBe("\uFEFFa");
  await nextFrame(page);
  expect(await textAt(page, 1, 0)).toBe("200");
});

test("pasted numbers are numbers, a pasted formula is a text, and lost digits are named", async ({
  page,
}) => {
  await openStory(page);
  await copyText(page, "1,234\t15%\n=1+1\t12345678901234567890");
  await press(page, first, 5, 3);
  await page.keyboard.press("ControlOrMeta+v");
  await expect.poll(() => textAt(page, 6, 3)).toBe("=1+1");
  const notices = page.locator(first).getByRole("status");
  await expect(notices.locator("p")).toHaveCount(1);

  await press(page, first, 8, 3);
  await page.keyboard.type("=SUM(D6:E6)");
  await page.keyboard.press("Enter");
  await expect.poll(() => textAt(page, 8, 3)).toBe("1234.15");

  await page.keyboard.type("12345678901234567890");
  await page.keyboard.press("Enter");
  await expect(notices.locator("p")).toHaveCount(2);
});

test("a paste over a locked cell is refused, then fills the others, and one undo takes it back", async ({
  page,
}) => {
  await openStory(page);
  await copyText(page, "1\t2\n3\t4");
  const block = (): Promise<string[]> =>
    Promise.all([textAt(page, 1, 0), textAt(page, 1, 1), textAt(page, 2, 0), textAt(page, 2, 1)]);
  const before = await block();

  await press(page, first, 1, 0);
  await page.keyboard.press("ControlOrMeta+v");
  await expect(page.locator(first).getByRole("status")).not.toBeEmpty();
  expect(await block()).toEqual(before);

  await press(page, first, 7, 4);
  await page.getByRole("button", { name: "Paste into the other cells" }).click();
  await expect.poll(block).toEqual(["1", "2", "3", before[3]]);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(block).toEqual(before);
});

test("a number that is wider than its cell is shortened or shows #, and never loses digits", async ({
  page,
}) => {
  await openStory(page);
  await page.evaluate(() => {
    const drawn: string[] = [];
    Object.assign(globalThis, { drawn });
    const { fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.fillText = function (...call) {
      drawn.push(call[0]);
      fillText.apply(this, call);
    };
  });
  const drawnFor = async (row: number, text: string): Promise<string[]> => {
    await press(page, first, row, 19);
    const before = await textAt(page, row, 19);
    await page.evaluate(() => Reflect.get(globalThis, "drawn").splice(0));
    await page.keyboard.type(text);
    await page.keyboard.press("Enter");
    await expect.poll(() => textAt(page, row, 19)).not.toBe(before);
    await nextFrame(page);
    const drawn: string[] = await page.evaluate(() => Reflect.get(globalThis, "drawn"));
    return [...new Set(drawn.filter((shown) => /^-?[\d.]+(E\+\d+)?$|^#+$/.test(shown)))];
  };
  const isIn = (drawn: string[], shape: RegExp): boolean => drawn.some((text) => shape.test(text));

  await page.mouse.move(600, 400);
  const long = await drawnFor(2, "123456789012345");
  expect(long).not.toContain("123456789012345");
  expect(isIn(long, /^1\.23\d+E\+14$/)).toBe(true);

  const fraction = await drawnFor(4, "-1234.56789012");
  expect(fraction).not.toContain("-1234.56789012");
  expect(isIn(fraction, /^-1234\.5\d+$/)).toBe(true);

  const styled = page.evaluate(() =>
    firstLook!.workbook.edit([
      {
        action: "setCellStyle",
        target: "Data!T7",
        style: { numberFormat: { code: "0.0000000000" } },
      },
    ]),
  );
  expect((await styled).status).toBe("changed");
  const formatted = await drawnFor(6, "1234");
  expect(isIn(formatted, /^#{3,}$/)).toBe(true);
});

test("a merged cell is drawn as one, with the borders of the cells at its edges", async ({
  page,
}) => {
  await openStory(page);
  const colors = await page.evaluate(async () => {
    const { workbook, nextFrame } = firstLook!;
    const border = { style: "thick", color: "#cf222e" } as const;
    workbook.merge("D5:E6");
    await workbook.edit([
      { action: "setCellStyle", target: "Data!D5", style: { fill: { solid: "#fff8c5" } } },
      { action: "setCellStyle", target: "Data!E6", style: { borders: { left: border } } },
      { action: "setCellStyle", target: "Data!D6:E6", style: { borders: { bottom: border } } },
    ]);
    await nextFrame();
    const canvas = document.querySelector<HTMLCanvasElement>("#first canvas")!;
    const colorAt = (x: number, y: number): string => {
      const at = [x * devicePixelRatio, y * devicePixelRatio] as const;
      const { data } = canvas.getContext("2d")!.getImageData(...at, 1, 1);
      return [...data.subarray(0, 3)].join();
    };
    const [left, top] = [48 + 3 * 92, 24 + 4 * 21];
    return {
      betweenColumns: colorAt(left + 91, top + 30),
      betweenRows: colorAt(left + 130, top + 20),
      below: colorAt(left + 130, top + 41),
    };
  });
  const fill = "255,248,197";
  expect(colors).toEqual({ betweenColumns: fill, betweenRows: fill, below: "207,34,46" });
});

test("a wrapped text breaks behind a blank, and its first line can be read", async ({ page }) => {
  await openStory(page);
  const drawn = await page.evaluate(async () => {
    const drawn: string[] = [];
    const { fillText } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.fillText = function (...call) {
      drawn.push(call[0]);
      fillText.apply(this, call);
    };
    const { status } = await firstLook!.workbook.edit([
      { action: "enterText", target: "Data!C5", text: "Delivered by the morning train" },
      { action: "setCellStyle", target: "Data!C5", style: { alignment: { wrapText: true } } },
    ]);
    await firstLook!.nextFrame();
    return [status, ...drawn];
  });
  expect(drawn[0]).toBe("changed");
  expect(drawn.some((text) => /^Delivered( by)? $/.test(text))).toBe(true);
  expect(drawn).not.toContain("Delivered by the morning train");
});

for (const pixelRatio of [1, 1.5, 2]) {
  for (const search of ["", "?frozen"]) {
    test(`a scrolled picture equals a fresh one, at ${pixelRatio} pixels${search}`, async ({
      browser,
      baseURL,
    }) => {
      const viewport = { width: 1940, height: 1960 };
      const page = await browser.newPage({ baseURL, deviceScaleFactor: pixelRatio, viewport });
      await openStory(page, search);
      const styled = await page.evaluate(async () => {
        const line = { style: "medium", color: "#cf222e" } as const;
        const dashed = { style: "dashed" } as const;
        for (const area of ["C8:E11", "B13:B60", "G20:T21"]) firstLook!.workbook.merge(area);
        const { status } = await firstLook!.workbook.edit([
          {
            action: "setCellStyle",
            target: "Data!B5:Z60",
            style: {
              font: { bold: true, underline: "double", strikethrough: true, size: 12 },
              borders: { top: line, left: line, bottom: dashed, right: dashed },
            },
          },
          {
            action: "setCellStyle",
            target: "Data!D1:E90",
            style: { fill: { solid: "#fff8c5" }, alignment: { vertical: "top" } },
          },
        ]);
        return status;
      });
      expect(styled).toBe("changed");
      await nextFrame(page);
      await page.locator(first).hover({ position: middleOf(10, 5) });
      const { width, height } = (await page.locator(first).boundingBox())!;
      // A border can only get lost where a strip ends with a row or a column.
      const toLastRow = ROW_HEIGHT - ((height - TITLE_HEIGHT) % ROW_HEIGHT);
      const toLastColumn = COLUMN_WIDTH - ((width - NUMBER_WIDTH) % COLUMN_WIDTH);
      for (const [right, down] of [
        [0, toLastRow],
        [0, 250],
        [0, -((toLastRow + 250) % ROW_HEIGHT)],
        [0, -31],
        [toLastColumn, 0],
        [300, 0],
        [-((toLastColumn + 300) % COLUMN_WIDTH), 0],
        [-45, 0],
      ] as const) {
        await page.mouse.wheel(right, down);
        await nextFrame(page);
        const scrolled = await pictureOf(page, first);
        await page.evaluate(() =>
          firstLook!.workbook.edit([{ action: "writeCells", target: "Data!CV2000", values: 1 }]),
        );
        await nextFrame(page);
        const isEqual = scrolled === (await pictureOf(page, first));
        expect(isEqual, `after ${right} to the right and ${down} down`).toBe(true);
      }
      await page.close();
    });
  }
}

for (const search of ["", "?frozen"]) {
  test(`one scrolled row draws one row, and its neighbour does nothing${search}`, async ({
    page,
  }) => {
    await openStory(page, search);
    await page.locator(first).hover({ position: middleOf(10, 5) });
    const untouched = await pictureOf(page, second);
    await page.evaluate(() => firstLook!.countFromZero());

    await page.mouse.wheel(0, ROW_HEIGHT);
    await nextFrame(page);
    const { views, texts } = await page.evaluate(() => firstLook!.workbook.counts);
    expect(views).toBe(1);
    // 20 cells and a row number, and the row that the strip's edge may cut.
    expect(texts).toBeLessThanOrEqual(2 * 21);
    expect((await pictureOf(page, second)) === untouched).toBe(true);
  });
}

for (const [order, before, after] of [
  ["", "", ""],
  [", also behind a formula", "=1+1", ""],
  [", also before a formula", "", "=1+2"],
] as const) {
  test(`a refused paste holds another workbook back${order}`, async ({ page }) => {
    const enterFormula = async (text: string, column: number): Promise<void> => {
      if (text === "") return;
      await press(page, first, 8, column);
      await page.keyboard.type(text);
      await page.keyboard.press("Enter");
    };
    await openStory(page);
    await copyText(page, "1\t2\n3\t4");
    await press(page, first, 1, 0);
    await page.evaluate(() => firstLook!.workbook.holdAnswers());
    await enterFormula(before, 3);
    await press(page, first, 1, 0);
    await page.keyboard.press("ControlOrMeta+v");
    await enterFormula(after, 4);
    const status = await page.evaluate(async () => {
      const shown = firstLook!.first.show(firstLook!.other);
      firstLook!.workbook.releaseAnswers();
      return (await shown).status;
    });
    expect(status).toBe("refused");
    await expect(page.locator(first).getByRole("status")).toContainText("protected range");

    const again = page.evaluate(async () => (await firstLook!.first.show(firstLook!.other)).status);
    expect(await again).toBe("changed");
  });
}

test("a grid can be closed twice and after its workbook, and its open text is entered", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 4, 1);
  await page.keyboard.type("open");
  await page.evaluate(() => {
    firstLook!.first.close();
    firstLook!.first.close();
  });
  await expect.poll(() => textAt(page, 4, 1)).toBe("open");

  await page.evaluate(async () => {
    await firstLook!.workbook.close();
    firstLook!.second.close();
  });
  await expect(page.locator(".sheetwrite-grid")).toHaveCount(0);
});

test("another workbook is shown only when the typed text is in the old one", async ({ page }) => {
  await openStory(page);
  await press(page, first, 2, 1);
  await page.keyboard.type("5");
  const showOther = (): Promise<string> =>
    page.evaluate(async () => (await firstLook!.first.show(firstLook!.other)).status);
  expect(await showOther()).toBe("refused");
  await expect(page.locator(first).getByRole("status")).toContainText("“5” was not entered.");

  await page.getByRole("button", { name: "Dismiss" }).click();
  await press(page, first, 4, 1);
  await page.keyboard.type("=1+2");
  expect(await showOther()).toBe("changed");
  expect(await textAt(page, 4, 1)).toBe("3");

  await press(page, first, 4, 1);
  await page.keyboard.type("9");
  await page.keyboard.press("Enter");
  await nextFrame(page);
  expect(await textAt(page, 4, 1)).toBe("3");
});

test("a text typed and scrolled away from after the engine has stopped is offered again", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 5, 1);
  await nextFrame(page);
  const picture = await pictureOf(page, first);
  await page.evaluate(() => {
    firstLook!.workbook.holdEngine();
    firstLook!.workbook.stopEngine();
  });
  await page.mouse.wheel(0, 3 * ROW_HEIGHT);
  await nextFrame(page);

  await page.keyboard.type("precious");
  await page.keyboard.press("Enter");
  await press(page, first, 5, 1);
  await nextFrame(page);
  expect((await pictureOf(page, first)) === picture).toBe(true);
  // One presses the cell that one sees in the old picture.
  await press(page, first, 7, 2);
  const { activeCell } = await page.evaluate(() => firstLook!.state.selection);
  expect(activeCell).toEqual({ row: 7, column: 2 });
  await page.keyboard.press("Shift+ArrowRight");
  await press(page, first, 5, 1);

  await page.evaluate(() => firstLook!.workbook.releaseEngine());
  const notice = page.locator(first).getByRole("status");
  await expect(notice).toContainText("“precious” was not entered, because its cell may be another");
  expect(await textAt(page, 5, 1)).toBe("601");
  await notice.getByRole("button", { name: "Enter in the selected cell" }).click();
  await expect(page.locator(`${first} textarea`)).toHaveValue("precious");
});

test("a workbook whose engine has stopped doesn't show the cells of the one before", async ({
  page,
}) => {
  await openStory(page);
  const colors = await page.evaluate(async () => {
    const { first, other } = firstLook!;
    other.holdEngine();
    other.stopEngine();
    await first.show(other);
    await firstLook!.nextFrame();
    const canvas = document.querySelector<HTMLCanvasElement>("#first canvas")!;
    const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
    return new Set(new Uint32Array(data.buffer)).size;
  });
  expect(colors).toBe(1);
});

test("a grid that is closed while another workbook waits holds on to none", async ({ page }) => {
  await openStory(page);
  await press(page, first, 4, 1);
  await page.keyboard.type("=1+2");
  const seen = await page.evaluate(async () => {
    const { workbook, other, first } = firstLook!;
    workbook.holdAnswers();
    const shown = first.show(other);
    first.close();
    workbook.releaseAnswers();
    const { status } = await shown;
    const late = await first.show(other);
    return [status, late.status, other.readers, other.listeners];
  });
  expect(seen).toEqual(["unchanged", "unchanged", 0, 0]);
  expect(await textAt(page, 4, 1)).toBe("3");
});

test("what is typed while another workbook waits for a formula goes below it", async ({ page }) => {
  await openStory(page);
  await press(page, first, 4, 1);
  await page.evaluate(() => firstLook!.workbook.holdAnswers());
  await page.keyboard.type("=1+2");
  const shown = page.evaluate(async () => (await firstLook!.first.show(firstLook!.other)).status);
  await expect.poll(() => page.evaluate(() => firstLook!.state.next !== null)).toBe(true);
  await page.keyboard.type("meanwhile");
  await page.evaluate(() => firstLook!.workbook.releaseAnswers());
  expect(await shown).toBe("changed");
  expect(await textAt(page, 4, 1)).toBe("3");
  expect(await textAt(page, 5, 1)).toBe("meanwhile");
});

test("when another workbook can't be opened, one types on in the old one", async ({ page }) => {
  await openStory(page);
  await press(page, first, 4, 1);
  await page.keyboard.type("7");
  const answer = await page.evaluate(async () => {
    const { first, other } = firstLook!;
    await other.close();
    return first.show(other).then(
      ({ status }) => status,
      () => "threw",
    );
  });
  expect(answer).toBe("threw");
  await page.keyboard.type("8");
  await page.keyboard.press("Enter");
  await expect.poll(() => textAt(page, 5, 1)).toBe("8");
  expect(await textAt(page, 4, 1)).toBe("7");
});

for (const isBack of [false, true]) {
  test(`of two workbooks the last one is shown, the old one again: ${isBack}`, async ({ page }) => {
    await openStory(page);
    await press(page, first, 4, 1);
    await page.keyboard.type("=1+2");
    const statuses = await page.evaluate(async (isBack) => {
      const { workbook, other, first } = firstLook!;
      workbook.holdAnswers();
      const calls = [first.show(other), first.show(isBack ? workbook : other)];
      workbook.releaseAnswers();
      return (await Promise.all(calls)).map(({ status }) => status);
    }, isBack);
    expect(statuses).toEqual(["unchanged", isBack ? "unchanged" : "changed"]);

    await press(page, first, 6, 1);
    await page.keyboard.type("9");
    await page.keyboard.press("Enter");
    await nextFrame(page);
    expect(await textAt(page, 6, 1)).toBe(isBack ? "9" : "701");
    const { readers, listeners } = await page.evaluate(() => firstLook!.other);
    expect([readers, listeners]).toEqual(isBack ? [0, 0] : [1, 1]);
  });
}

test("a press points at cells while a formula waits for them, and else enters the text", async ({
  page,
}) => {
  await openStory(page);
  await press(page, first, 5, 4);
  await page.keyboard.type("=SUM(");
  const box = (await page.locator(first).boundingBox())!;
  const [from, to] = [middleOf(0, 0), middleOf(1, 1)];
  await page.mouse.move(box.x + from.x, box.y + from.y);
  await page.mouse.down();
  await page.mouse.move(box.x + to.x, box.y + to.y);
  await page.mouse.up();
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(A1:B2");
  await press(page, first, 1, 0);
  await expect(page.locator(`${first} textarea`)).toHaveValue("=SUM(A2");
  await page.mouse.move(box.x + from.x, box.y + from.y);
  await page.mouse.down();
  await page.keyboard.press("Escape");
  await page.mouse.move(box.x + to.x, box.y + to.y);
  await page.mouse.up();
  expect(await page.evaluate(() => firstLook!.state.draft)).toBeNull();

  await page.keyboard.type("=SUM(A1:B2");
  await page.keyboard.type(")");
  await press(page, first, 9, 9);
  await expect.poll(() => textAt(page, 5, 4)).toBe("602");
  expect(await page.evaluate(() => firstLook!.state.selection.activeCell)).toEqual({
    row: 9,
    column: 9,
  });
});
