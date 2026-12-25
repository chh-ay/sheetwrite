import { customers } from "../../docs/src/showcases/stack/react/customers.js";
import { expect, test } from "./fixtures.js";

const dollars = (amount: number) => `$${amount.toLocaleString("en-US")}`;
const berlin = customers.filter(({ city }) => city === "Berlin");
const revenue = berlin.reduce((sum, customer) => sum + customer.revenue, 0);

// /react/: a bar filters the sheet, and a number in the sheet moves its bar.
test("the bars and the sheet are one @portability", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/react/");
  const bar = page.getByRole("button", { name: /Berlin/ });
  await expect(bar).toContainText(dollars(revenue), { timeout: 30_000 });
  await bar.click();
  await expect(bar).toHaveAttribute("aria-pressed", "true");

  // With Berlin alone in view, the first row is Berlin's first customer.
  const sheet = await page.locator(".sw-stack__app main").boundingBox();
  if (sheet === null) throw new Error("The sheet has no box");
  await page.mouse.click(sheet.x + sheet.width - 100, sheet.y + 54);
  await page.keyboard.type("90000");
  await page.keyboard.press("Enter");
  await expect(bar).toContainText(dollars(revenue - (berlin[0]?.revenue ?? 0) + 90_000));
  await page.keyboard.press("ControlOrMeta+z");
  await expect(bar).toContainText(dollars(revenue));

  await bar.click();
  await expect(bar).toHaveAttribute("aria-pressed", "false");
});

// One margin on both sides, and columns as wide as the sheet: also after the window changes.
test("a showcase keeps its edges at every width @portability", async ({ page }) => {
  await page.goto("/react/");
  await expect(page.locator(".bars strong").first()).toHaveText(/[1-9]/, { timeout: 30_000 });
  for (const width of [2560, 1280, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await expect
      .poll(() =>
        page.evaluate(() => {
          const sheet = document.querySelector(".sw-stack__app > main");
          const scroller = document.querySelector(".sheetwrite-scroller");
          if (sheet === null || scroller === null) return null;
          const { left, right } = sheet.getBoundingClientRect();
          const margins = [left, document.documentElement.clientWidth - right].map(Math.round);
          const title = document.querySelector("h1")?.getBoundingClientRect().left ?? 0;
          return {
            isEven: margins[0] === margins[1] && Math.round(title) === margins[0],
            sideways: scroller.scrollWidth - scroller.clientWidth,
          };
        }),
      )
      .toEqual({ isEven: true, sideways: 0 });
  }
});
