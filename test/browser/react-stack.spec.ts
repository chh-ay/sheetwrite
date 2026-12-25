import { expect, test } from "./fixtures.js";

// /react/: the chart and the sheet are one set of cells, whichever of them the reader changes.
test("the chart follows the sheet, and its flag writes the sheet @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/react/");
  const share = page.locator(".futures-share strong");
  await expect(share).toHaveText("91%", { timeout: 30_000 });

  const flag = page.getByRole("slider", { name: "New money arrives in" });
  await expect(flag).toHaveAttribute("aria-valuetext", "Nov 27");
  await flag.focus();
  for (let press = 0; press < 3; press++) await page.keyboard.press("ArrowRight");
  await expect(flag).toHaveAttribute("aria-valuetext", "Feb 28");
  await expect(share).not.toHaveText("91%");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(flag).toHaveAttribute("aria-valuetext", "Jan 28");

  // The blue number for new people a month: B8.
  const sheet = page.locator(".sw-stack__app main");
  const box = await sheet.boundingBox();
  if (box === null) throw new Error("The sheet has no box");
  await page.mouse.click(box.x + 260, box.y + 32 + 7.5 * 28);
  await page.keyboard.type("2");
  await page.keyboard.press("Enter");
  await expect(share).toHaveText("0%");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(share).not.toHaveText("0%");

  // Text over a month's revenue, E4: the plan has an error, and undo brings the chart back.
  await page.mouse.click(box.x + 520, box.y + 32 + 3.5 * 28);
  await page.keyboard.type("abc");
  await page.keyboard.press("Enter");
  await expect(share).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(share).toHaveText(/^[1-9]\d%$/);
});
