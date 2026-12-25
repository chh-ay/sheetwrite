import type { Page } from "@playwright/test";

import { customers } from "../../docs/src/showcases/stack/react/customers.js";
import { expect, test } from "./fixtures.js";

// "Does it fit our stack?": in each app, the sheet and what stands over it are one.

const dollars = (amount: number) => `$${amount.toLocaleString("en-US")}`;
const berlin = customers.filter(({ city }) => city === "Berlin");
const revenue = berlin.reduce((sum, customer) => sum + customer.revenue, 0);

async function open(page: Page, path: string): Promise<{ right: number; top: number }> {
  await page.goto(path);
  // The app's number over the sheet, once the sheet has its data.
  const number = page.locator(".sw-stack__app :is(strong, b)").filter({ hasText: /[1-9]/ });
  await expect(number.first()).toBeVisible({ timeout: 30_000 });
  const sheet = await page.locator(".sw-stack__app main").boundingBox();
  if (sheet === null) throw new Error("The sheet has no box");
  return { right: sheet.x + sheet.width, top: sheet.y };
}

test("React: a bar filters the sheet, and a number in the sheet moves its bar @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const sheet = await open(page, "/react/");
  const bar = page.getByRole("button", { name: /Berlin/ });
  await expect(bar).toContainText(dollars(revenue));
  await bar.click();
  await expect(bar).toHaveAttribute("aria-pressed", "true");
  // The filter is a step of the sheet, so undo takes it from the bar, too.
  await page.keyboard.press("ControlOrMeta+z");
  await expect(bar).toHaveAttribute("aria-pressed", "false");
  await bar.click();

  // With Berlin alone in view, the first row is Berlin's first customer.
  await page.mouse.click(sheet.right - 100, sheet.top + 54);
  await page.keyboard.type("90000");
  await page.keyboard.press("Enter");
  await expect(bar).toContainText(dollars(revenue - (berlin[0]?.revenue ?? 0) + 90_000));
  await page.keyboard.press("ControlOrMeta+z");
  await expect(bar).toContainText(dollars(revenue));

  await bar.click();
  await expect(bar).toHaveAttribute("aria-pressed", "false");
});

test("Vue: a press fills a whole gap in one step, and a day can be filled up @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "/vue/");
  const empty = page.getByText(/places? (is|are) empty/);
  await expect(empty).toHaveText("8 places are empty");

  // The barista's gap is three half hours; the keyboard reaches it, and undo takes all three back.
  const evening = page.getByRole("button", { name: "Add: Barista, 18:00 to 19:30" });
  await expect(evening).toHaveCount(3);
  await evening.first().press("Enter");
  await expect(empty).toHaveText("5 places are empty");
  await expect(evening).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(empty).toHaveText("8 places are empty");

  const gaps = page.getByRole("button", { name: /^Add: / });
  while ((await gaps.count()) > 0) {
    const before = await empty.textContent();
    await gaps.first().click();
    await expect(empty).not.toHaveText(before ?? "");
  }
  await expect(empty).toHaveText("0 places are empty");
});

test("Vue: on a phone, a finger beside a small gap fills the nearest one", async ({ browser }) => {
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 },
    hasTouch: true,
  });
  const page = await context.newPage();
  await open(page, "/vue/");
  const kitchen = page.getByRole("button", { name: "Add: Kitchen, 8:30 to 9:00" });
  const box = await kitchen.boundingBox();
  if (box === null) throw new Error("The gap has no box");
  expect(box.width).toBeLessThan(20);
  await page.touchscreen.tap(box.x - 12, box.y + box.height / 2);
  await expect(kitchen).toHaveCount(0);
  await expect(page.getByText("7 places are empty")).toBeVisible();
  await context.close();
});

test("Svelte: a pressed field selects its amount, and a new amount changes its size @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "/svelte/");
  const clothes = page.getByRole("button", { name: /^Clothes/ });
  const size = async () => {
    const box = await clothes.boundingBox();
    return box === null ? 0 : Math.round(box.width * box.height);
  };
  const before = await size();
  await clothes.click();
  await page.keyboard.type("600");
  await page.keyboard.press("Enter");
  await expect(clothes).toHaveAccessibleName("Clothes: $600 of $140");
  await expect.poll(size).toBeGreaterThan(2 * before);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(size).toBe(before);
});

test("Svelte: on a phone, the small fields stand together, and none is empty", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, "/svelte/");
  const all = page.locator(".month button");
  await expect(all.filter({ hasText: /^\d+ more \$\d+/ })).toHaveCount(1);
  for (const text of await all.allTextContents()) expect(text.trim()).not.toBe("");
});

test("Plain TypeScript: the letter has each key before Enter, and the same sum after it @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "/vanilla/");
  const letter = page.locator(".desk article");
  await expect(letter).toContainText("To pay $3,080.52");

  await letter.getByRole("button", { name: /Oak table/ }).click();
  await page.keyboard.type("3");
  await expect(letter).toContainText("3 × $640.00");
  await expect(letter).toContainText("To pay $4,616.52");
  await page.keyboard.press("Escape");
  await expect(letter).toContainText("To pay $3,080.52");

  // The rug's discount, two cells to the right of its quantity.
  await letter.getByRole("button", { name: /Wool rug/ }).click();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.type("7%");
  await expect(letter).toContainText("7% off");
  await expect(letter).toContainText("To pay $3,111.24");
  await page.keyboard.press("Enter");
  await expect(letter).toContainText("To pay $3,111.24");
});

test("Filter, sort, validate: a district filters the sheet and the map, and a rent must be a number @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const sheet = await open(page, "/showcases/data-tools/");
  const facts = page.locator(".town > p");
  const dots = page.locator(".town circle:not([data-gone])");
  await expect(facts).toHaveText(/^1,200 flats/);
  await page.getByRole("button", { name: "Harbour" }).click();
  await expect(facts).not.toHaveText(/^1,200 flats/);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(facts).toHaveText(/^1,200 flats/);
  await page.getByRole("button", { name: "Harbour" }).click();
  await expect(facts).not.toHaveText(/^1,200 flats/);
  await expect(facts).toHaveText(new RegExp(`^${await dots.count()} flats`));
  const before = (await facts.textContent()) ?? "";

  // The rent stands in the last column but one.
  await page.mouse.click(sheet.right - 130, sheet.top + 80);
  await page.keyboard.type("cheap");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Write the rent as a number, such as 1400.")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.keyboard.type("50");
  await page.keyboard.press("Enter");
  await expect(facts).toHaveText(/from \$50$/);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(facts).toHaveText(before);
});

test("Your rows: a cake pulled to the next step changes its order, and undo brings it back @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "/showcases/host-rows/");
  const heads = page.locator(".bakery h2");
  await expect(heads).toHaveText(["Ordered 5", "Baking 4", "Ready 3"]);
  const cake = await page.getByRole("button", { name: /Emma Wolf/ }).boundingBox();
  const baking = await heads.nth(1).boundingBox();
  if (cake === null || baking === null) throw new Error("The bakery has no boxes");
  await page.mouse.move(cake.x + cake.width / 2, cake.y + cake.height / 2);
  await page.mouse.down();
  await page.mouse.move(baking.x + 40, cake.y + cake.height / 2, { steps: 6 });
  await page.mouse.up();
  await expect(heads).toHaveText(["Ordered 4", "Baking 5", "Ready 3"]);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(heads).toHaveText(["Ordered 5", "Baking 4", "Ready 3"]);
});

test("Performance: a press on the picture opens that minute's row @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, "/showcases/performance/");
  const years = await page.locator(".years canvas").boundingBox();
  if (years === null) throw new Error("The picture has no box");
  await page.mouse.click(years.x + years.width - 2, years.y + 2);
  await expect(page.getByText(/^Row 99\d,\d{3} of 1,000,000$/)).toBeVisible();
});

declare global {
  interface Window {
    /** The numbers that the last drawn frame had no room for. */
    __cutNumbers?: string[];
  }
}

// One margin on both sides, columns as wide as the sheet, and no ##### for a number: also after the window changes.
test("the apps keep their edges and numbers at every width @portability", async ({ page }) => {
  await page.addInitScript(() => {
    const draw = CanvasRenderingContext2D.prototype.fillText;
    let [frame, drawn] = [0, -1];
    const tick = () => {
      frame += 1;
      requestAnimationFrame(tick);
    };
    tick();
    CanvasRenderingContext2D.prototype.fillText = function (text, ...place) {
      if (drawn !== frame) window.__cutNumbers = [];
      drawn = frame;
      if (/^#+$/.test(text)) window.__cutNumbers?.push(text);
      draw.call(this, text, ...place);
    };
  });
  test.setTimeout(120_000);
  const showcases = ["data-tools", "host-rows", "performance"].map((id) => `/showcases/${id}/`);
  for (const path of ["/react/", "/vue/", "/svelte/", "/vanilla/", ...showcases]) {
    await open(page, path);
    for (const width of [2560, 1728, 1280, 820, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await expect
        .poll(
          () =>
            page.evaluate(() => {
              const parts = document.querySelectorAll(".sw-stack__app > *");
              const scroller = document.querySelector(".sheetwrite-scroller");
              if (parts.length < 2 || scroller === null) return null;
              const boxes = [...parts].map((part) => part.getBoundingClientRect());
              const left = Math.min(...boxes.map((box) => box.left));
              const right = Math.max(...boxes.map((box) => box.right));
              // To the body's edge: beside it the page keeps room for a scroll bar.
              const end = document.body.getBoundingClientRect().right - right;
              const title = document.querySelector("h1")?.getBoundingClientRect().left ?? 0;
              return {
                margins: [left, end, title].map(Math.round).join(" "),
                sideways: scroller.scrollWidth - scroller.clientWidth,
                cutNumbers: window.__cutNumbers,
              };
            }),
          { message: `${path} at ${width} px` },
        )
        .toEqual({
          margins: expect.stringMatching(/^(\d+) \1 \1$/),
          sideways: 0,
          cutNumbers: [],
        });
    }
  }
});
