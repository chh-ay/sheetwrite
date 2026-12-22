import type { Locator, Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

// The name box and formula bar are public pieces (`@sheetwrite/core/shell`)
// that hosts mount in their own markup, with no `.sheetwrite-shell` around
// them. Core's stylesheets alone must keep them one control high and one line.

/** The control height under a fine pointer at the default text size. */
const CONTROL_HEIGHT_PX = 32;
/** shell.css sizes the name box to four control heights under a fine pointer. */
const NAME_BOX_WIDTH_PX = 4 * CONTROL_HEIGHT_PX;
/** Longer than the field is wide, so a wrapping field would grow a line. */
const LONG_FORMULA = `=SUM(${Array.from({ length: 40 }, (_, index) => `A${index + 1}`).join(",")})`;

const TOUCH_TARGET_PX = 44;

interface FieldLook {
  readonly width: number;
  readonly height: number;
  readonly resize: string;
}

/** The rendered box and resize of the field that matches `selector`. */
function field_look(page: Page, selector: string): Promise<FieldLook> {
  return page.locator(selector).evaluate((field) => {
    const box = field.getBoundingClientRect();
    return { width: box.width, height: box.height, resize: getComputedStyle(field).resize };
  });
}

/** Opens the fixture and makes A1, which holds `Widget`, the active cell. */
async function open_at_a1(page: Page): Promise<void> {
  await page.goto("/test/formula-controls/");
  await expect(page.locator("[data-mounted]")).toBeAttached({ timeout: 30_000 });
  await page.locator(".sheetwrite-shell-namebox").fill("A1");
  await page.locator(".sheetwrite-shell-namebox").press("Enter");
  await expect(page.locator(".sheetwrite")).toBeFocused();
}

/** What the row shows and where the keys go. */
async function expect_ready(page: Page, cell: string, text: string): Promise<void> {
  await expect(page.locator(".sheetwrite-shell-namebox")).toHaveValue(cell);
  await expect(page.locator(".sheetwrite-shell-formula")).toHaveValue(text);
  await expect(page.locator(".sheetwrite")).toBeFocused();
  await expect(page.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Enter" })).toBeDisabled();
}

/** Presses the middle of `button` with a pen, which only Chromium's protocol can send. */
async function pen_press(page: Page, button: Locator): Promise<void> {
  const box = await button.boundingBox();
  if (box === null) throw new Error("the button is not shown");
  const session = await page.context().newCDPSession(page);
  const at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  for (const type of ["mousePressed", "mouseReleased"] as const) {
    await session.send("Input.dispatchMouseEvent", {
      ...at,
      type,
      button: "left",
      clickCount: 1,
      pointerType: "pen",
    });
  }
}

for (const pointer of ["mouse", "finger", "pen"] as const) {
  test.describe(`by ${pointer}`, () => {
    test.use({ hasTouch: pointer === "finger" });

    for (const place of ["cell", "bar"] as const) {
      const portability = pointer === "pen" ? "" : " @portability";
      test(`Cancel drops and Enter stores an edit typed in the ${place} @fixture${portability}`, async ({
        page,
      }) => {
        await open_at_a1(page);
        const type = async (text: string): Promise<void> => {
          if (place === "bar") await page.locator(".sheetwrite-shell-formula").fill(text);
          else await page.keyboard.type(text);
        };
        const press = async (name: string): Promise<void> => {
          const button = page.getByRole("button", { name });
          if (pointer === "pen") await pen_press(page, button);
          else if (pointer === "finger") await button.tap();
          else await button.click();
        };

        await type("dropped");
        await press("Cancel");
        await expect_ready(page, "first", "Widget");

        await type("stored");
        await press("Enter");
        await expect_ready(page, "first", "stored");
      });
    }
  });
}

test("the keyboard reaches Cancel and Enter from the bar without ending the edit @fixture", async ({
  page,
}) => {
  await open_at_a1(page);
  const field = page.locator(".sheetwrite-shell-formula");

  await field.fill("dropped");
  for (let step = 0; step < 3; step++) await page.keyboard.press("Shift+Tab");
  await expect(page.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Space");
  await expect_ready(page, "first", "Widget");
});

test("Enter keeps a formula that does not parse open, and Cancel still drops it @fixture", async ({
  page,
}) => {
  await open_at_a1(page);
  await page.keyboard.type("=1+");
  await page.getByRole("button", { name: "Enter" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "OK" }).click();
  await expect(page.locator(".sheetwrite-shell-formula")).toHaveValue("=1+");

  await page.getByRole("button", { name: "Cancel" }).click();
  await expect_ready(page, "first", "Widget");
});

test("Enter moves to the next of several selected cells, as in Excel @fixture", async ({
  page,
}) => {
  await open_at_a1(page);
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.type("stored");
  await page.getByRole("button", { name: "Enter" }).click();
  await expect_ready(page, "A2", "Gadget");
});

test("Insert Function starts a formula from the function list, and Cancel leaves the cell @fixture", async ({
  page,
}) => {
  await open_at_a1(page);
  await page.getByRole("button", { name: "Insert Function" }).click();
  await page.getByRole("option", { name: "AVERAGE", exact: true }).click();
  await expect(page.locator(".sheetwrite-shell-formula")).toHaveValue("=AVERAGE(");

  await page.getByRole("button", { name: "Cancel" }).click();
  await expect_ready(page, "first", "Widget");

  // In a bar that already has the focus on an empty cell, too.
  await page.keyboard.press("Delete");
  await page.locator(".sheetwrite-shell-formula").click();
  await page.getByRole("button", { name: "Insert Function" }).click();
  await expect(page.getByRole("option", { name: "AVERAGE", exact: true })).toBeAttached();
  await expect(page.locator(".sheetwrite-shell-formula")).toHaveValue("=");
});

test("the name box lists the sheet's names, then the tables, and goes to one @fixture", async ({
  page,
}) => {
  await open_at_a1(page);
  await page.getByRole("button", { name: "Names and tables" }).click();
  await expect(page.getByRole("option")).toHaveText(["first", "Total", "Orders"]);
  await page.getByRole("option", { name: "Total" }).click();
  await expect_ready(page, "Total", "");

  await page.locator(".sheetwrite-shell-namebox").press("Alt+ArrowDown");
  await expect(page.getByRole("option")).toHaveText(["first", "hers", "Total", "Orders"]);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect_ready(page, "first", "Widget");
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 320, height: 700 }, hasTouch: true, isMobile: true });

  test("an edit brings up whole touch targets without moving the sheet @fixture", async ({
    page,
  }) => {
    await open_at_a1(page);
    const sheet_top = async () => (await page.locator(".sheetwrite").boundingBox())?.y;
    const idle_top = await sheet_top();

    await page.locator(".sheetwrite-shell-formula").tap();
    for (const name of ["Cancel", "Enter", "Insert Function"]) {
      const box = await page.getByRole("button", { name }).boundingBox();
      expect(box?.width).toBeGreaterThanOrEqual(TOUCH_TARGET_PX);
      expect(box?.height).toBeGreaterThanOrEqual(TOUCH_TARGET_PX);
    }
    expect(await sheet_top()).toBe(idle_top);
  });
});

test("the name box and formula bar keep their one-line size outside the shell @fixture", async ({
  page,
}) => {
  await page.goto("/test/formula-controls/");
  await expect(page.locator("[data-mounted]")).toBeAttached({ timeout: 30_000 });
  expect(await page.locator(".sheetwrite-shell").count()).toBe(0);

  const name_box = await field_look(page, ".sheetwrite-name-box");
  expect(name_box.width).toBeCloseTo(NAME_BOX_WIDTH_PX, 0);
  expect(name_box.height).toBeCloseTo(CONTROL_HEIGHT_PX, 0);

  const formula = await field_look(page, ".sheetwrite-shell-formula");
  expect(formula.height).toBeCloseTo(CONTROL_HEIGHT_PX, 0);
  expect(formula.resize).toBe("none");

  // One line of text stays one line, however long, as inside the shell.
  await page.locator(".sheetwrite-shell-formula").fill(LONG_FORMULA);
  expect((await field_look(page, ".sheetwrite-shell-formula")).height).toBeCloseTo(
    CONTROL_HEIGHT_PX,
    0,
  );
});

test("Enter in the name box gives the grid the keys outside the shell, as Excel does @fixture", async ({
  page,
}) => {
  await page.goto("/test/formula-controls/");
  await expect(page.locator("[data-mounted]")).toBeAttached({ timeout: 30_000 });
  const name_box = page.locator(".sheetwrite-shell-namebox");

  await name_box.fill("A2");
  await name_box.press("Enter");
  await expect(page.locator(".sheetwrite")).toBeFocused();
  await expect(name_box).toHaveValue("A2");
});
