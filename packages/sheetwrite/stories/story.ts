import { expect, type Page } from "@playwright/test";

export const ROW_HEIGHT = 21;
export const COLUMN_WIDTH = 92;
export const TITLE_HEIGHT = 24;
export const NUMBER_WIDTH = 48;

export const first = "#first .sheetwrite-grid";
export const second = "#second .sheetwrite-grid";

export async function openStory(page: Page, search = ""): Promise<void> {
  await page.goto(`/${search}`);
  await expect(page.locator("#status")).toContainText("is locked");
  await nextFrame(page);
}

export async function nextFrame(page: Page): Promise<void> {
  await page.evaluate(() => firstLook!.nextFrame());
}

export async function press(page: Page, grid: string, row: number, column: number): Promise<void> {
  await page.locator(grid).click({ position: middleOf(row, column) });
}

export function middleOf(row: number, column: number): { x: number; y: number } {
  return {
    x: NUMBER_WIDTH + (column + 0.5) * COLUMN_WIDTH,
    y: TITLE_HEIGHT + (row + 0.5) * ROW_HEIGHT,
  };
}

export const textAt = (page: Page, row: number, column: number): Promise<string> =>
  page.evaluate(([at, across]) => firstLook!.textAt(at!, across!), [row, column]);

/** The text is copied with real keys, because a page can't fill every browser's clipboard. */
export async function copyText(page: Page, text: string): Promise<void> {
  await page.locator("#source").fill(text);
  await page.locator("#source").press("ControlOrMeta+a");
  await page.locator("#source").press("ControlOrMeta+c");
}

/** What the canvas of the cells holds, as one text. */
export const pictureOf = (page: Page, grid: string): Promise<string> =>
  page
    .locator(`${grid} > canvas`)
    .first()
    .evaluate((canvas) => (canvas as HTMLCanvasElement).toDataURL());
