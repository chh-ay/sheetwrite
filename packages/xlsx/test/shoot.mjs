// Screenshots the SVGs render-svg wrote, with the checkout's design tokens, at 2x (Excel's export scale).
// Usage (from a checkout root): node shoot.mjs rendered.json out-dir [light|dark]
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { chromium } from "@playwright/test";

const [input, out, theme = "light"] = process.argv.slice(2);
const DEVICE_SCALE = 2;
const charts = JSON.parse(readFileSync(input, "utf8"));
const tokens = readFileSync("packages/core/styles/tokens.css", "utf8");
mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ deviceScaleFactor: DEVICE_SCALE });
  for (const chart of charts) {
    await page.setViewportSize({
      width: Math.ceil(chart.width) + 40,
      height: Math.ceil(chart.height) + 40,
    });
    await page.setContent(
      `<!doctype html><html data-theme="${theme}"><head><style>${tokens} body{margin:0;background:var(--sheetwrite-bg)} .sheetwrite{display:inline-block;background:var(--sheetwrite-bg)}</style></head><body><div class="sheetwrite" id="host">${chart.svg}</div></body></html>`,
    );
    await page.locator("#host svg").screenshot({ path: join(out, `${chart.name}.png`) });
  }
} finally {
  await browser.close();
}
