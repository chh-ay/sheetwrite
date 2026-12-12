import { chromium } from "@playwright/test";
const [site, out, width, ...paths] = process.argv.slice(2);
const MAX_HEIGHT_PX = 3200;
const browser = await chromium.launch();
const context = await browser.newContext({ baseURL: site, viewport: { width: Number(width), height: 844 }, hasTouch: true, isMobile: true, deviceScaleFactor: 1 });
const page = await context.newPage();
for (const path of paths) {
  await page.goto(path, { timeout: 60000 });
  await page.waitForTimeout(3000);
  const height = Math.min(MAX_HEIGHT_PX, await page.evaluate(() => document.documentElement.scrollHeight));
  await page.screenshot({ path: `${out}/${width}-${path.replace(/\W+/g, "_")}.png`, fullPage: true, clip: { x: 0, y: 0, width: Number(width), height } });
}
await browser.close();
