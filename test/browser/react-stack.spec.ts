import { expect, test } from "./fixtures.js";

// /react/: the guide leads through a planner whose picture and sheet are one set of cells.
test("the planner closes its gap, and the guide counts the lines that did it @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/react/");
  const app = page.locator("#stack-app");
  const guide = page.getByRole("region", { name: "What to do" });
  const result = app.locator("output");
  await expect(result).toContainText("1 person missing", { timeout: 30_000 });

  await app.getByRole("button", { name: /^Clara/ }).click();
  await expect(result).toContainText("0 people missing");
  await guide.getByRole("button", { name: /lines of yours/ }).click();
  await expect(page.locator("#stack-code [data-lit]").first()).toContainText("function giveShift");
  await page.keyboard.press("Escape");
  await expect(page.locator("#stack-code")).toBeHidden();

  // Omar's shift gets selected; its fill handle pulls it to midnight.
  const corner = app.locator(".sheetwrite-fill-handle");
  const before = await corner.boundingBox();
  await guide.getByRole("button", { name: "Next" }).click();
  await expect.poll(async () => (await corner.boundingBox())?.y).not.toBe(before?.y);
  const handle = await corner.boundingBox();
  if (handle === null) throw new Error("The selected shift has no fill handle");
  await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
  await page.mouse.down();
  await page.mouse.move(handle.x + 100, handle.y, { steps: 5 });
  await page.mouse.up();
  await expect(guide).toContainText("0 lines of yours");

  await guide.getByRole("button", { name: "Next" }).click();
  await app.locator(".sheetwrite-host, main > *").first().focus();
  await page.keyboard.type("6");
  await page.keyboard.press("Enter");
  await expect(result).toContainText("3 people missing");
  await guide.getByRole("button", { name: "Undo it" }).click();
  await expect(result).toContainText("0 people missing");
  await expect(guide).toContainText(/Planner\.tsx: \d+ lines/);
});
