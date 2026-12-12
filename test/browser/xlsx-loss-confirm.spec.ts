import type { Download } from "@playwright/test";

import { expect, test } from "./fixtures.js";

test("a save that drops a Data Model table from Excel asks first: Cancel writes no file, Export writes it @fixture", async ({
  page,
}) => {
  await page.goto("/test/xlsx-loss/");
  const result = page.locator("#result");
  await expect(result).toHaveAttribute("data-status", "ready", { timeout: 30_000 });
  const downloads: Download[] = [];
  page.on("download", (download) => downloads.push(download));
  const dialog = page.getByRole("alertdialog", { name: "Export XLSX" });

  // As opened, Excel's model is written back whole, so the save asks nothing.
  await page.getByTestId("download").click();
  await expect(result).toHaveText("downloaded");
  await expect.poll(() => downloads.length).toBe(1);
  await expect(dialog).toHaveCount(0);

  // After an edit, the save would write Sheetwrite's model, which cannot hold Orders.
  await page.getByTestId("edit").click();
  await page.getByTestId("download").click();
  await expect(dialog).toContainText("Orders");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(result).toHaveText("cancelled");
  await expect(dialog).toHaveCount(0);
  expect(downloads).toHaveLength(1);

  await page.getByTestId("download").click();
  await dialog.getByRole("button", { name: "Export", exact: true }).click();
  await expect(result).toHaveText("downloaded");
  await expect.poll(() => downloads.length).toBe(2);
  expect(downloads[1]?.suggestedFilename()).toBe("loss.xlsx");
});
