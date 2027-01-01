import { readFileSync } from "node:fs";

import { expect, type Page, test } from "@playwright/test";

import { COLUMN_WIDTH, first, middleOf, nextFrame, openStory, ROW_HEIGHT } from "./story.js";

/**
 * What each key and press makes of each kind of selection: the selected cells, the active one,
 * and the changed cells of A1:N20. `∅` is empty and `*` is bold. A line with `?` at its end is
 * as we think that Excel does it; no recording was found for it. One with `≠` differs from Excel.
 */
const table = readFileSync(new URL("selection-cases.txt", import.meta.url), "utf8");
const MARK = / *([?]|≠ .*)$/gm;

const at = (cell: string) => middleOf(Number(cell.slice(1)) - 1, cell.charCodeAt(0) - 65);
const title = (column: number) => ({ x: 48 + (column + 0.5) * COLUMN_WIDTH, y: 12 });
const number = (row: number) => ({ x: 24, y: 24 + (row - 0.5) * ROW_HEIGHT });

type Point = { x: number; y: number };
const press = (page: Page, position: Point, modifiers: ("Shift" | "ControlOrMeta")[] = []) =>
  page.locator(first).click({ position, modifiers });

async function drag(page: Page, from: Point, to: Point): Promise<void> {
  const box = (await page.locator(first).boundingBox())!;
  await page.mouse.move(box.x + from.x, box.y + from.y);
  await page.mouse.down();
  await page.mouse.move(box.x + to.x, box.y + to.y, { steps: 2 });
  await page.mouse.up();
}

const starts: Record<string, (page: Page) => Promise<void>> = {
  "one cell F9": (page) => press(page, at("F9")),
  "area F9:G11": (page) => drag(page, at("F9"), at("G11")),
  "areas F9:G10,I12": async (page) => {
    await drag(page, at("F9"), at("G10"));
    await press(page, at("I12"), ["ControlOrMeta"]);
  },
  "rows 9:10": (page) => drag(page, number(9), number(10)),
  "column F": (page) => press(page, title(5)),
  "merge C5:D7": (page) => press(page, at("D6")),
};

const acts: Record<string, (page: Page) => Promise<void>> = {
  nothing: async () => {},
  Enter: (page) => page.keyboard.press("Enter"),
  "Shift+Enter": (page) => page.keyboard.press("Shift+Enter"),
  Tab: (page) => page.keyboard.press("Tab"),
  ArrowDown: (page) => page.keyboard.press("ArrowDown"),
  ArrowRight: (page) => page.keyboard.press("ArrowRight"),
  "Shift+ArrowDown": (page) => page.keyboard.press("Shift+ArrowDown"),
  "Shift+ArrowRight": (page) => page.keyboard.press("Shift+ArrowRight"),
  "Shift+ArrowUp": (page) => page.keyboard.press("Shift+ArrowUp"),
  "Shift+press H13": (page) => press(page, at("H13"), ["Shift"]),
  "Ctrl+press H13": (page) => press(page, at("H13"), ["ControlOrMeta"]),
  "Shift+row 13": (page) => press(page, number(13), ["Shift"]),
  "Ctrl+Space": (page) => page.keyboard.press("ControlOrMeta+Space"),
  "Shift+Space": (page) => page.keyboard.press("Shift+Space"),
  "Ctrl+A": (page) => page.keyboard.press("ControlOrMeta+a"),
  "Ctrl+A, Ctrl+A": async (page) => {
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.press("ControlOrMeta+a");
  },
  Delete: (page) => page.keyboard.press("Delete"),
  Backspace: (page) => page.keyboard.press("Backspace"),
  "type x, Enter": async (page) => {
    await page.keyboard.type("x");
    await page.keyboard.press("Enter");
  },
  "type x, Ctrl+Enter": async (page) => {
    await page.keyboard.type("x");
    await page.keyboard.press("ControlOrMeta+Enter");
  },
  "Ctrl+B": (page) => page.keyboard.press("ControlOrMeta+b"),
  "paste p": async (page) => {
    await page.keyboard.press("ControlOrMeta+v");
  },
};

for (const [start, select] of Object.entries(starts)) {
  test(`each key and press, from ${start}`, async ({ page }) => {
    test.setTimeout(120_000);
    const lines: string[] = [];
    for (const [name, act] of Object.entries(acts)) {
      await openStory(page);
      await page.evaluate(async () => {
        firstLook!.workbook.merge("C5:D7");
        await firstLook!.workbook.edit([
          { action: "writeCells", target: "Data!CV2000", values: 1 },
        ]);
        await firstLook!.nextFrame();
      });
      if (name === "paste p") {
        await page.locator("#source").fill("p");
        await page.locator("#source").press("ControlOrMeta+a");
        await page.locator("#source").press("ControlOrMeta+c");
      }
      const look = () =>
        page.evaluate(() => {
          const cells: string[] = [];
          for (let row = 0; row < 20; row++) {
            for (let column = 0; column < 14; column++) {
              const bold = firstLook!.lookAt(row, column).bold ? "*" : "";
              cells.push(firstLook!.textAt(row, column) + bold);
            }
          }
          return cells;
        });
      await select(page);
      const before = await look();
      await act(page);
      await nextFrame(page);
      const after = await look();
      const changed = after.flatMap((text, index) => {
        if (text === before[index]) return [];
        const cell = String.fromCharCode(65 + (index % 14)) + (Math.floor(index / 14) + 1);
        return [`${cell}=${text || "∅"}`];
      });
      const shown =
        changed.length > 9 ? [...changed.slice(0, 8), `+${changed.length - 8}`] : changed;
      const [cells, active] = await page.evaluate(() => firstLook!.selected);
      const draft = await page.evaluate(() => firstLook!.state.draft?.text);
      if (draft !== undefined) shown.push(` draft"${draft}"`);
      const told = await page.locator(first).getByRole("status").innerText();
      if (told) shown.push(told);
      lines.push(`${name} | ${cells} @${active} | ${shown.join(" ")}`.trimEnd());
    }
    const [, expected = ""] = table.replaceAll(MARK, "").split(`### ${start}\n`);
    expect(lines.join("\n")).toBe(expected.split("\n###")[0]!.trimEnd());
  });
}
