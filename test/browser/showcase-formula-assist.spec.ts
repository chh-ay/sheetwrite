import { expect, test } from "./fixtures.js";

// The formula assist showcase: ghost text in the formula bar, its keys, and
// "Watch it", which types through the bar's own input path.

test("suggests the empty total from its neighbours, Tab takes it, and = on the filled cell starts again @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/showcases/formula-assist/");
  const target = page.getByRole("button", { name: "Click the empty total C14" });
  const bar = page.getByRole("textbox", { name: "Formula bar" });
  const ghost = page.locator(".sheetwrite-formula-ghost");
  await target.click();
  await expect(bar).toBeFocused();
  await page.keyboard.type("=");
  await expect(ghost).toHaveText("SUM(C2:C13)");
  await page.keyboard.press("Tab");
  await expect(bar).toHaveValue("=SUM(C2:C13)");
  await expect(ghost).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("formula-assist-saved")).toHaveText("Keystrokes saved: 10");

  await target.click();
  await page.keyboard.type("=");
  await expect(bar).toHaveValue("=");
  await expect(ghost).toHaveText("SUM(C2:C13)");
});

test("Watch it types the total and the margin and takes both suggestions", async ({ page }) => {
  await page.goto("/showcases/formula-assist/");
  const watch = page.getByTestId("formula-assist-watch");
  await expect(watch).toBeEnabled({ timeout: 30_000 });
  await watch.click();
  await expect(page.getByText("C14 =SUM(C2:C13) →")).toBeVisible({ timeout: 20_000 });
  await expect(page.getByText("D8 =B8-C8 →")).toBeVisible({ timeout: 20_000 });
  await expect(watch).toBeEnabled();
});
