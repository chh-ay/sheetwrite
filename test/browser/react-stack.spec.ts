import { expect, test } from "./fixtures.js";

// /react/: the shown file runs beside its code. Its numbers are cells, so a pull on the
// drawing, an entry in the sheet and an undo reach both sides.
test("the shelf writes cells, follows its formulas and takes an undo @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/react/");
  const app = page.locator("#stack-app");
  const result = app.locator("output");
  await expect(result).toHaveText("120 × 160 cm $163", { timeout: 30_000 });

  const corner = app.getByRole("slider", { name: "Size of the shelf" });
  await corner.press("ArrowRight");
  await expect(result).toHaveText("130 × 160 cm $171");

  // B5 is the price of the wood; Enter goes on to B6.
  const sheet = await app.locator("main canvas").first().boundingBox();
  if (sheet === null) throw new Error("The price sheet has no canvas");
  await page.mouse.click(sheet.x + 220, sheet.y + 32 + 28 * 4 + 14);
  await page.keyboard.type("60");
  await page.keyboard.press("Enter");
  await expect(result).toHaveText("130 × 160 cm $243");
  await expect(
    page.getByRole("listitem").filter({ hasText: "Change the price rule" }),
  ).toContainText("(done)");

  await app.getByRole("button", { name: "Start the sale" }).click();
  await expect(result).toHaveText("130 × 160 cm $194");
  await page.mouse.click(sheet.x + 220, sheet.y + 32 + 28 * 6 + 14);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(result).toHaveText("130 × 160 cm $243");
});
