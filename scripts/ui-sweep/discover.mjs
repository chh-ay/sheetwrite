// Lists every ribbon tab with its buttons, for writing the state flows.
// Usage: node discover.mjs <path> <ready button> [name box reference] [sheet tab]
import { launch, open_context } from "./common.mjs";

const [path, ready, reference, sheet_tab] = process.argv.slice(2);
const browser = await launch("chromium");
const context = await open_context(browser, "1440", "light");
const page = await context.newPage();
await page.goto(path);
await page.getByRole("button", { name: ready }).waitFor({ timeout: 30_000 });
if (sheet_tab) await page.getByRole("tab", { name: sheet_tab, exact: true }).click();
if (reference) {
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill(reference);
  await name_box.press("Enter");
}
const ribbon = page.getByRole("region", { name: "Ribbon" }).first();
const tabs = await ribbon.getByRole("tab").allTextContents();
for (const tab of tabs) {
  await ribbon.getByRole("tab", { name: tab.trim(), exact: true }).click();
  const buttons = await ribbon
    .locator("button:visible, [role=combobox]:visible")
    .evaluateAll((elements) =>
      elements.map((element) => element.getAttribute("aria-label") ?? element.textContent?.trim()),
    );
  process.stdout.write(`## ${tab.trim()}\n${buttons.join(" | ")}\n`);
}
await browser.close();
