import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { datePickerModule } from "../src/date-picker-module.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { customEditorModule } from "../src/lazy-ui.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellEditor, Grid, GridOptions } from "../src/types.js";
import { makeColumnarData, makeWorkbook, mountHost } from "./fixtures.js";

/** 2/29/2024. */
const LEAP_DAY_2024 = 45_351;
/** Excel's fictional 29 February 1900. */
const FICTIONAL_LEAP_DAY = 60;
const CELL = { sheet: "s1", row: 0, col: 1 };

beforeAll(async () => {
  await initSheetwrite();
  await datePickerModule.load();
  await customEditorModule.load();
});

let restore_stubs: () => void;

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

const mounted: { grid: Grid; store: SheetwriteStore }[] = [];

afterEach(() => {
  for (const { grid, store } of mounted.splice(0)) {
    grid.destroy();
    store.dispose();
  }
  restore_stubs();
  document.body.innerHTML = "";
});

function make_grid(
  number_format: string,
  value: number | null,
  options: Pick<GridOptions, "datePicker" | "editors"> = {},
  locale?: string,
): { grid: Grid; store: SheetwriteStore; host: HTMLDivElement } {
  const workbook = makeWorkbook(10);
  Object.assign(workbook.sheets[0]!.columns[1]!, {
    type: "date",
    numberFormat: number_format,
    numberLocale: locale,
  });
  const store = new SheetwriteStore(workbook, makeColumnarData(10));
  store.applyTransaction({
    patches: [{ op: "set", addr: CELL, value: { kind: "literal", value } }],
  });
  const host = mountHost();
  const grid = new GridImpl(host, { workbook, ...options }, store);
  mounted.push({ grid, store });
  return { grid, store, host };
}

/** The picker opens once its code is here, in a microtask after the editor. */
async function picker_of(host: HTMLElement): Promise<HTMLElement | null> {
  await Promise.resolve();
  await Promise.resolve();
  return host.querySelector<HTMLElement>(".sheetwrite-date-picker");
}

function key(target: Element | null, init: KeyboardEventInit): void {
  target?.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
}

function editor_of(host: HTMLElement): HTMLTextAreaElement | null {
  return host.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor");
}

describe("date picker", () => {
  it("moves the chosen day by the calendar's keys and commits it with Enter", async () => {
    const { grid, store, host } = make_grid("yyyy-mm-dd", LEAP_DAY_2024);
    grid.beginEdit(0, 1);
    expect(await picker_of(host)).not.toBeNull();
    key(editor_of(host), { key: "ArrowDown", altKey: true });
    const day = (): HTMLElement | null => host.querySelector('[data-day][tabindex="0"]');
    expect(document.activeElement).toBe(day());

    key(day(), { key: "ArrowRight" });
    key(day(), { key: "ArrowDown" });
    // Page Down keeps the day of the month: 8 March becomes 8 April.
    key(day(), { key: "PageDown" });
    expect(editor_of(host)?.value).toBe("4/8/2024");
    key(day(), { key: "Enter" });

    expect(store.getCell(CELL).resolved).toBe(LEAP_DAY_2024 + 1 + 7 + 31);
    expect(host.querySelector(".sheetwrite-date-picker")).toBeNull();
  });

  it("cancels the edit on Escape and shows no picker for typed entry until Alt+Down", async () => {
    const { grid, store, host } = make_grid("yyyy-mm-dd", LEAP_DAY_2024);
    grid.beginEdit(0, 1);
    await picker_of(host);
    key(editor_of(host), { key: "ArrowDown", altKey: true });
    key(host.querySelector('[data-day][tabindex="0"]'), { key: "ArrowRight" });
    key(document.activeElement, { key: "Escape" });
    expect(store.getCell(CELL).resolved).toBe(LEAP_DAY_2024);
    expect(editor_of(host)).toBeNull();

    grid.beginEdit(0, 1, "3");
    expect(await picker_of(host)).toBeNull();
    key(editor_of(host), { key: "ArrowDown", altKey: true });
    expect(await picker_of(host)).not.toBeNull();
  });

  it("follows the text typed in the editor and commits a clicked day at once", async () => {
    const { grid, store, host } = make_grid("d mmm yyyy", LEAP_DAY_2024);
    grid.beginEdit(0, 1);
    await picker_of(host);
    const editor = editor_of(host);
    if (editor === null) throw new Error("cell editor missing");
    editor.value = "2024-07-04";
    editor.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText" }));
    const chosen = host.querySelector<HTMLElement>('[data-day][aria-selected="true"]');
    expect(chosen?.textContent).toBe("4");

    host.querySelector<HTMLElement>(`[data-day="${Number(chosen?.dataset.day) + 1}"]`)?.click();
    expect(store.getCell(CELL).resolved).toBe(45_478);
  });

  it("shows Excel's 29 February 1900 and stores its serial", async () => {
    const { grid, store, host } = make_grid("yyyy-mm-dd", 59);
    grid.beginEdit(0, 1);
    const picker = await picker_of(host);
    const in_month = [...(picker?.querySelectorAll("[data-day]:not([data-outside])") ?? [])];
    expect(in_month.length).toBe(29);
    in_month[in_month.length - 1]?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(store.getCell(CELL).resolved).toBe(FICTIONAL_LEAP_DAY);
  });

  it("sets the time of a date and time with its fields", async () => {
    const { grid, store, host } = make_grid("yyyy-mm-dd hh:mm AM/PM", LEAP_DAY_2024 + 0.375);
    grid.beginEdit(0, 1);
    const picker = await picker_of(host);
    const hour = picker?.querySelector<HTMLInputElement>('input[aria-label="Hour"]') ?? null;
    expect(hour?.value).toBe("09");
    key(hour, { key: "ArrowUp" });
    picker?.querySelector<HTMLButtonElement>(".sheetwrite-segment:last-child")?.click();
    key(hour, { key: "Enter" });
    expect(store.getCell(CELL).resolved).toBe(LEAP_DAY_2024 + 22 / 24);
  });

  // Six rows each: December 2026 runs into a week 53, January 2021 starts in one.
  it.each([
    ["iso", "en-US", "2026-12-15", "49 50 51 52 53 1"],
    ["iso", "en-US", "2021-01-15", "53 1 2 3 4 5"],
    ["iso", "en-US", "2024-12-15", "48 49 50 51 52 1"],
    // Weeks start on Sunday, and January 1 is always in week 1.
    ["locale", "en-US", "2026-12-15", "49 50 51 52 1 2"],
    ["locale", "de-DE", "2026-12-15", "49 50 51 52 53 1"],
    // Portugal starts on Sunday, too, but its first week needs four days.
    ["locale", "pt-PT", "2026-12-15", "48 49 50 51 52 1"],
  ] as const)(
    "numbers the weeks by %s for %s around %s",
    async (week_numbers, locale, day, weeks) => {
      const serial = Date.parse(day) / 86_400_000 + 25_569;
      const options = { datePicker: { weekNumbers: week_numbers } };
      const { grid, host } = make_grid("yyyy-mm-dd", serial, options, locale);
      grid.beginEdit(0, 1);
      const picker = await picker_of(host);

      const labels = [...(picker?.querySelectorAll("[role=rowheader]") ?? [])];
      expect(labels.map((label) => label.textContent).join(" ")).toBe(weeks);
    },
  );

  it("refuses a way to count weeks it does not know", () => {
    const options = { datePicker: { weekNumbers: "ISO" as "iso" } };

    expect(() => make_grid("yyyy-mm-dd", LEAP_DAY_2024, options)).toThrow(
      'datePicker.weekNumbers is "iso" or "locale"',
    );
  });

  it("keeps the keys and the written date with week numbers, and shows none by default", async () => {
    const options = { datePicker: { weekNumbers: "iso" } } as const;
    const { grid, store, host } = make_grid("yyyy-mm-dd", LEAP_DAY_2024, options);
    grid.beginEdit(0, 1);
    await picker_of(host);
    key(editor_of(host), { key: "ArrowDown", altKey: true });

    // Thursday, then the ISO week's Monday, and Friday of the week after.
    key(document.activeElement, { key: "Home" });
    expect(document.activeElement?.getAttribute("data-day")).toBe(String(LEAP_DAY_2024 - 3));
    key(document.activeElement, { key: "ArrowDown" });
    for (let step = 0; step < 4; step++) key(document.activeElement, { key: "ArrowRight" });
    key(document.activeElement, { key: "Enter" });
    expect(store.getCell(CELL).resolved).toBe(LEAP_DAY_2024 + 8);

    const plain = make_grid("yyyy-mm-dd", LEAP_DAY_2024);
    plain.grid.beginEdit(0, 1);
    expect((await picker_of(plain.host))?.querySelector("[role=rowheader]")).toBeNull();
  });

  it("turns off, or edits date cells with the host's editor in its place", async () => {
    const off = make_grid("yyyy-mm-dd", LEAP_DAY_2024, { datePicker: false });
    off.grid.beginEdit(0, 1);
    expect(await picker_of(off.host)).toBeNull();

    const mounts: number[] = [];
    const swap: CellEditor = {
      mount(host, context) {
        mounts.push(typeof context.value === "number" ? context.value : -1);
        host.append(document.createElement("input"));
        return { update() {}, reposition() {}, commit: () => undefined, cancel() {}, destroy() {} };
      },
    };
    const swapped = make_grid("yyyy-mm-dd", LEAP_DAY_2024, { datePicker: swap });
    swapped.grid.beginEdit(0, 1);
    expect(mounts).toEqual([LEAP_DAY_2024]);
    expect(editor_of(swapped.host)).toBeNull();
  });
});
