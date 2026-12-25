import type { Grid, PagedStoreStats } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteScaleGrid?: Grid & { store: { getPagedStats(sheet: string): PagedStoreStats } };
  }
}

// A page of rows that nobody edited may leave the memory; an edit may not.
test("a typed number outlives its page of rows in a sheet of a billion cells @fixture", async ({
  page,
}) => {
  await page.goto("/test/billion-cells/?small-cache");
  const stats = () =>
    page.evaluate(() => window.__sheetwriteScaleGrid?.store.getPagedStats("scale"));
  const state = (row: number) =>
    page.evaluate(
      (at) =>
        window.__sheetwriteScaleGrid?.store.getCellLoadState?.({ sheet: "scale", row: at, col: 2 }),
      row,
    );
  const go_to = (row: number) =>
    page.evaluate((at) => {
      const addr = { sheet: "scale", row: at, col: 2 };
      window.__sheetwriteScaleGrid?.setSelection({ kind: "cell", addr });
      window.__sheetwriteScaleGrid?.scrollToCell(addr);
    }, row);
  await expect.poll(async () => (await stats())?.loadedCells ?? 0).toBeGreaterThan(0);

  const [edited, clean] = [741_999, 737_903];
  await go_to(clean);
  await expect.poll(() => state(clean)).toBe("loaded-value");
  await go_to(edited);
  await expect.poll(() => state(edited)).toBe("loaded-value");
  await page.locator(".sheetwrite").first().focus();
  await page.keyboard.type("777777");
  await page.keyboard.press("Enter");
  await expect.poll(() => state(edited)).toBe("local-edit");

  // Other pages push the untouched one out.
  for (let row = 10_000; (await state(clean)) !== "unloaded"; row += 7_500) {
    expect(row, "the untouched page never left").toBeLessThan(700_000);
    await go_to(row);
    await expect.poll(() => state(row)).toBe("loaded-value");
  }
  const after = await stats();
  expect(after?.allocatedBytes).toBeLessThanOrEqual(1024 * 1024);
  expect(after?.dirtyCells).toBe(1);

  await go_to(edited);
  const value = () =>
    page.evaluate(
      (row) =>
        window.__sheetwriteScaleGrid?.store.getCell({ sheet: "scale", row, col: 2 }).resolved,
      edited,
    );
  await expect.poll(value).toBe(777_777);
});
