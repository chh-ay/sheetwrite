import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { numberFormatCode, numberFormatLabel, numberFormatParts } from "../src/format-presets.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { PaintedStyle, Renderer } from "../src/types.js";
import {
  answerDialog,
  elementAdded,
  makeColumnarData,
  makeWorkbook,
  mountHost,
} from "./fixtures.js";

// Excel's Format Cells dialog (Ctrl+1):
// https://support.microsoft.com/en-us/office/available-number-formats-in-excel-0afe8f52-97db-41f1-b972-4b46e9f1e8d2

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;
let grid: GridImpl;
let store: SheetwriteStore;
let host: HTMLDivElement;

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
  const workbook = makeWorkbook(10);
  store = new SheetwriteStore(workbook, makeColumnarData(10));
  host = mountHost();
  grid = new GridImpl(host, { workbook }, store);
});

afterEach(() => {
  grid.destroy();
  store.dispose();
  restore_stubs();
});

const cell = (row: number, col: number) => store.getCell({ sheet: "s1", row, col });

/** Ctrl+1 on the grid over `r0..r1` × `c0..c1` (B1:B2 by default), then the open dialog. */
async function open_format_cells(r0 = 0, c0 = 1, r1 = 1, c1 = 1): Promise<HTMLDialogElement> {
  grid.setSelection({
    kind: "range",
    range: { sheet: "s1", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } },
  });
  const event = new KeyboardEvent("keydown", {
    key: "1",
    code: "Digit1",
    ctrlKey: true,
    bubbles: true,
    cancelable: true,
  });
  host.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(true);
  return elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
}

/** Show the tab named `name` and return its panel. */
function show_tab(dialog: HTMLElement, name: string): HTMLElement {
  const tab = [...dialog.querySelectorAll<HTMLElement>("[role=tab]")].find(
    (candidate) => candidate.textContent === name,
  );
  if (!tab) throw new Error(`no ${name} tab`);
  tab.click();
  return document.getElementById(tab.getAttribute("aria-controls") ?? "")!;
}

/** Press the button named `name` (its label or its text) inside `scope`. */
function press(scope: HTMLElement, name: string): void {
  const button = [...scope.querySelectorAll<HTMLButtonElement>("button")].find(
    (candidate) => (candidate.getAttribute("aria-label") ?? candidate.textContent) === name,
  );
  if (!button) throw new Error(`no ${name} button`);
  button.click();
}

function control<T extends HTMLElement>(dialog: HTMLElement, label: string, type: new () => T): T {
  for (const wrapper of dialog.querySelectorAll("label")) {
    if (wrapper.firstChild?.textContent !== label && wrapper.textContent !== label) continue;
    const found = wrapper.querySelector("input, [role=combobox], output");
    if (found instanceof type) return found;
  }
  throw new Error(`no ${label} control`);
}

function set_value(element: HTMLInputElement | HTMLButtonElement, value: string): void {
  element.value = value;
  element.dispatchEvent(new Event("change", { bubbles: true }));
}

/** The shown list labelled `label`: Category, or the Type list of the chosen category. */
function listbox(dialog: HTMLElement, label: string): HTMLElement {
  for (const list of dialog.querySelectorAll<HTMLElement>("[role=listbox]")) {
    if (list.closest("[hidden]") !== null) continue;
    const title = document.getElementById(list.getAttribute("aria-labelledby") ?? "");
    if (title?.textContent === label) return list;
  }
  throw new Error(`no ${label} list`);
}

/** Press the option `value` of the list labelled `label`. */
function choose(dialog: HTMLElement, label: string, value: string): void {
  const option = [...listbox(dialog, label).querySelectorAll<HTMLElement>("[role=option]")].find(
    (candidate) => candidate.dataset.value === value,
  );
  if (!option) throw new Error(`no ${value} in ${label}`);
  option.click();
}

/** The selected option of the list labelled `label`. */
function chosen(dialog: HTMLElement, label: string): string | undefined {
  return listbox(dialog, label).querySelector<HTMLElement>("[aria-selected=true]")?.dataset.value;
}

describe("Format Cells", () => {
  it("opens with Ctrl+1 as a labelled dialog with Excel's five tabs", async () => {
    const dialog = await open_format_cells();
    expect(dialog.getAttribute("role")).toBe("dialog");
    expect(document.getElementById(dialog.getAttribute("aria-labelledby") ?? "")?.textContent).toBe(
      "Format Cells",
    );
    const tabs = [...dialog.querySelectorAll<HTMLElement>("[role=tab]")];
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      "Number",
      "Alignment",
      "Font",
      "Border",
      "Fill",
    ]);
    expectSame(document.activeElement, tabs[0]!);
    tabs[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    expectSame(document.activeElement, tabs[1]!);
    expect(tabs[1]!.getAttribute("aria-selected")).toBe("true");
    const panels = [...dialog.querySelectorAll<HTMLElement>("[role=tabpanel]")];
    expect(panels.map((panel) => panel.hidden)).toEqual([true, false, true, true, true]);
    tabs[1]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    tabs[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    expectSame(document.activeElement, tabs[4]!);

    await answerDialog(host, "Cancel");
    expectSame(document.activeElement, host);
    expect(cell(0, 1).style).toBeNull();
  });

  it("applies the number, alignment, font, border and fill changes as one undo step", async () => {
    const dialog = await open_format_cells();
    choose(dialog, "Category", "Percentage");
    set_value(control(dialog, "Decimal places", HTMLInputElement), "1");
    expect(control(dialog, "Sample", HTMLOutputElement).textContent).toBe("50.0%");
    set_value(control(dialog, "Horizontal", HTMLButtonElement), "center");
    show_tab(dialog, "Font");
    choose(dialog, "Font style", "bold");
    press(show_tab(dialog, "Border"), "Outline");
    const fill = show_tab(dialog, "Fill").querySelector<HTMLInputElement>(
      "input[aria-label='More colors']",
    )!;
    fill.value = "#ffcc00";
    fill.dispatchEvent(new Event("input", { bubbles: true }));
    await answerDialog(host, "OK");

    expect(cell(1, 1).style).toMatchObject({
      numberFormat: { code: "0.0%" },
      font: { bold: true },
      fill: { solid: "#ffcc00" },
      alignment: { horizontal: "center" },
    });
    expect(cell(0, 1).style?.borders?.top).toMatchObject({ style: "thin" });
    expect(cell(1, 1).style?.borders?.bottom).toMatchObject({ style: "thin" });
    expect(cell(1, 1).style?.font?.italic).toBeUndefined();

    grid.actions.undo();
    expect(cell(0, 1).style).toBeNull();
    expect(cell(1, 1).style).toBeNull();
  });

  // Excel's dialogs: Alt+Down opens a drop-down list, arrow keys move in it and
  // the first letter of an option selects it (Keyboard shortcuts in Excel,
  // "Use dialog boxes"):
  // https://support.microsoft.com/en-us/office/keyboard-shortcuts-in-excel-1798d9d5-842a-42b8-9c99-9b7213f0040f
  it("chooses from a drop-down list with the keyboard and typeahead", async () => {
    const dialog = await open_format_cells();
    show_tab(dialog, "Alignment");
    const horizontal = control(dialog, "Horizontal", HTMLButtonElement);
    const key = (name: string, init: KeyboardEventInit = {}): KeyboardEvent => {
      const event = new KeyboardEvent("keydown", {
        key: name,
        bubbles: true,
        cancelable: true,
        ...init,
      });
      horizontal.dispatchEvent(event);
      return event;
    };
    const active = (): string | null | undefined =>
      document.getElementById(horizontal.getAttribute("aria-activedescendant") ?? "")?.textContent;
    horizontal.focus();

    key("ArrowDown", { altKey: true });
    expect(horizontal.getAttribute("aria-expanded")).toBe("true");
    const list = document.getElementById(horizontal.getAttribute("aria-controls") ?? "");
    expect(list?.getAttribute("role")).toBe("listbox");
    expect(dialog.contains(list)).toBe(true);
    expect(active()).toBe("General");
    key("ArrowDown");
    expect(active()).toBe("Left (Indent)");
    key("End");
    expect(active()).toBe("Distributed (Indent)");
    key("Home");
    expect(active()).toBe("General");
    key("c");
    key("e");
    expect(active()).toBe("Center");
    // Escape closes the list only; the dialog stays open.
    expect(key("Escape").defaultPrevented).toBe(true);
    expect(horizontal.getAttribute("aria-expanded")).toBe("false");
    expect(horizontal.value).toBe("general");
    expect(dialog.open).toBe(true);

    key("r");
    expect(active()).toBe("Right (Indent)");
    key("Enter");
    expect(horizontal.getAttribute("aria-expanded")).toBe("false");
    expect(horizontal.value).toBe("right");
    expect(horizontal.textContent).toBe("Right (Indent)");
    await answerDialog(host, "OK");
    expect(cell(1, 1).style?.alignment?.horizontal).toBe("right");
  });

  // Excel's Alignment tab: an indent for Left, Right and Distributed, Shrink
  // to fit for text that does not wrap, and Orientation's Vertical Text or
  // angle (https://support.microsoft.com/en-us/office/align-or-rotate-text-in-a-cell-8b9d6b3a-1a2f-4ab5-9e61-81e3fd4bbe39).
  it("applies the Alignment tab's indent, Shrink to fit and orientation, and opens on it from Orientation", async () => {
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 1, col: 1 } },
    });
    grid.actions.formatCells({ tab: "alignment" });
    const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    const panels = [...dialog.querySelectorAll<HTMLElement>("[role=tabpanel]")];
    expect(panels.map((panel) => panel.hidden)).toEqual([true, false, true, true, true]);

    const indent = control(dialog, "Indent", HTMLInputElement);
    const shrink = control(dialog, "Shrink to fit", HTMLInputElement);
    const degrees = control(dialog, "Degrees", HTMLInputElement);
    set_value(control(dialog, "Horizontal", HTMLButtonElement), "center");
    expect(indent.disabled).toBe(true);
    set_value(control(dialog, "Horizontal", HTMLButtonElement), "right");
    expect(indent.disabled).toBe(false);
    set_value(indent, "2");
    const wrap = control(dialog, "Wrap text", HTMLInputElement);
    wrap.click();
    expect(shrink.disabled).toBe(true);
    wrap.click();
    expect(shrink.disabled).toBe(false);
    shrink.click();
    set_value(degrees, "-30");
    await answerDialog(host, "OK");
    expect(cell(1, 1).style).toEqual({
      alignment: { horizontal: "right", rotation: { degrees: -30 }, shrinkToFit: true, indent: 2 },
    });

    const again = await open_format_cells();
    show_tab(again, "Alignment");
    press(again, "Vertical text");
    expect(control(again, "Degrees", HTMLInputElement).disabled).toBe(true);
    await answerDialog(host, "OK");
    expect(cell(1, 1).style?.alignment?.rotation).toEqual({ stacked: true });
  });

  it("shows a custom code's sample in its section's color, and keeps OK from closing while the code is empty", async () => {
    const dialog = await open_format_cells();
    choose(dialog, "Category", "Custom");
    const code = [...dialog.querySelectorAll<HTMLInputElement>("input[type=text]")][0]!;
    const type = (text: string) => {
      code.value = text;
      code.dispatchEvent(new Event("input", { bubbles: true }));
    };
    const sample = control(dialog, "Sample", HTMLOutputElement);
    // Excel's Sample shows the number in its format section's color.
    type("[Red]0.0");
    expect([sample.textContent, sample.style.color]).toEqual(["0.5", "#ff0000"]);
    type("0.0");
    expect([sample.textContent, sample.style.color]).toEqual(["0.5", ""]);
    type("");
    dialog.querySelector<HTMLButtonElement>(".sheetwrite-dialog-default")!.click();
    expect(dialog.isConnected).toBe(true);
    expectSame(document.activeElement, code);
    type('0.0 "kg"');
    await answerDialog(host, "OK");
    expect(cell(0, 1).style?.numberFormat).toEqual({ code: '0.0 "kg"' });
  });

  it("offers Excel's Fraction types and the Text category", async () => {
    let dialog = await open_format_cells();
    choose(dialog, "Category", "Fraction");
    const types = [...listbox(dialog, "Type").querySelectorAll("[role=option]")];
    expect(types.map((option) => option.textContent)).toContain("As quarters (2/4)");
    choose(dialog, "Type", "# ?/4");
    expect(control(dialog, "Sample", HTMLOutputElement).textContent).toBe(" 2/4");
    await answerDialog(host, "OK");
    expect(cell(0, 1).style?.numberFormat).toEqual({ code: "# ?/4" });

    dialog = await open_format_cells();
    expect(chosen(dialog, "Category")).toBe("Fraction");
    // The list takes its keys: Down moves to Text, the category after Scientific.
    listbox(dialog, "Category").dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }),
    );
    listbox(dialog, "Category").dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }),
    );
    expect(chosen(dialog, "Category")).toBe("Text");
    expect(control(dialog, "Sample", HTMLOutputElement).textContent).toBe("0.5");
    await answerDialog(host, "OK");
    expect(cell(1, 1).style?.numberFormat).toEqual({ code: "@" });
  });

  it("previews a change on the selected cells while it is open, and Cancel puts them back", async () => {
    // The style the grid paints for B1 in each frame.
    const painted: Array<PaintedStyle | undefined> = [];
    const recorder: Renderer = {
      mount() {},
      setLayout() {},
      setViewport() {},
      paint(view) {
        const index = (0 - view.rows.start) * view.cols.length + view.cols.indexOf(1);
        painted.push(view.styles[view.styleIds[index] ?? 0]);
      },
      setTheme() {},
      setRenderers() {},
      destroy() {},
    };
    expect(Reflect.set(grid, "renderer", recorder)).toBe(true);
    let changes = 0;
    grid.on("change", () => changes++);

    const dialog = await open_format_cells();
    show_tab(dialog, "Font");
    choose(dialog, "Font style", "bold");
    grid.refresh();
    expect(painted.at(-1)?.bold).toBe(true);
    expect(cell(0, 1).style?.font?.bold).toBeUndefined();

    await answerDialog(host, "Cancel");
    grid.refresh();
    expect(painted.at(-1)?.bold).toBeUndefined();
    expect(changes).toBe(0);
  });

  it("maps Excel's Font style list to bold and italic", async () => {
    /** B1's bold and italic, each on or off. */
    const face = () => [
      cell(0, 1).style?.font?.bold === true,
      cell(0, 1).style?.font?.italic === true,
    ];
    let dialog = await open_format_cells();
    show_tab(dialog, "Font");
    expect(chosen(dialog, "Font style")).toBe("regular");
    choose(dialog, "Font style", "bold");
    await answerDialog(host, "OK");
    expect(face()).toEqual([true, false]);

    for (const [from, to, after] of [
      ["bold", "italic", [false, true]],
      ["italic", "boldItalic", [true, true]],
      ["boldItalic", "regular", [false, false]],
    ] as const) {
      dialog = await open_format_cells();
      show_tab(dialog, "Font");
      expect(chosen(dialog, "Font style")).toBe(from);
      choose(dialog, "Font style", to);
      await answerDialog(host, "OK");
      expect(face(), to).toEqual([...after]);
    }
  });

  it("draws Excel's border lines: Outline and Inside in the chosen style, and a line's button takes it off", async () => {
    let dialog = await open_format_cells(0, 1, 1, 2);
    let border = show_tab(dialog, "Border");
    choose(dialog, "Style", "dashed");
    press(border, "Outline");
    press(border, "Inside");
    await answerDialog(host, "OK");
    const dashed = { style: "dashed" };
    // B1:C2: the outline on the outer edges, the inside lines between the cells.
    expect(cell(0, 1).style?.borders).toMatchObject({
      top: dashed,
      left: dashed,
      right: dashed,
      bottom: dashed,
    });
    expect(cell(1, 2).style?.borders).toMatchObject({ bottom: dashed, right: dashed });

    dialog = await open_format_cells(0, 1, 1, 2);
    border = show_tab(dialog, "Border");
    choose(dialog, "Style", "dashed");
    const top = [...border.querySelectorAll("button")].find(
      (button) => button.getAttribute("aria-label") === "Top border",
    )!;
    expect(top.getAttribute("aria-pressed")).toBe("true");
    top.click();
    expect(top.getAttribute("aria-pressed")).toBe("false");
    await answerDialog(host, "OK");
    // Only the top line came off; the cell's other lines stay.
    expect(cell(0, 1).style?.borders?.top).toBeUndefined();
    expect(cell(0, 1).style?.borders).toMatchObject({ left: dashed, bottom: dashed });

    dialog = await open_format_cells(0, 1, 1, 2);
    press(show_tab(dialog, "Border"), "None");
    await answerDialog(host, "OK");
    expect(cell(0, 1).style?.borders).toBeUndefined();
    expect(cell(1, 2).style?.borders).toBeUndefined();
  });

  it("fills from Excel's palette, and No Color takes the fill off", async () => {
    let dialog = await open_format_cells();
    press(show_tab(dialog, "Fill"), "Blue, Accent 1");
    await answerDialog(host, "OK");
    expect(cell(1, 1).style?.fill).toEqual({ solid: "#4472c4" });

    dialog = await open_format_cells();
    const fill = show_tab(dialog, "Fill");
    const chosen_swatch = fill.querySelector("[role=radio][aria-checked=true]");
    expect(chosen_swatch?.getAttribute("aria-label")).toBe("Blue, Accent 1");
    press(fill, "No Color");
    await answerDialog(host, "OK");
    expect(cell(1, 1).style?.fill).toBeUndefined();
  });

  // https://support.microsoft.com/en-us/office/underline-cell-contents-entire-cells-or-rows-on-a-worksheet-417059bf-a786-4654-b7da-a9c7a337d5cb
  it("offers Excel's Underline styles on the Font tab", async () => {
    let dialog = await open_format_cells();
    show_tab(dialog, "Font");
    set_value(control(dialog, "Underline", HTMLButtonElement), "doubleAccounting");
    await answerDialog(host, "OK");
    expect(cell(0, 1).style?.font?.underline).toBe("doubleAccounting");

    dialog = await open_format_cells();
    show_tab(dialog, "Font");
    const underline = control(dialog, "Underline", HTMLButtonElement);
    expect(underline.value).toBe("doubleAccounting");
    set_value(underline, "none");
    await answerDialog(host, "OK");
    expect(cell(0, 1).style?.font?.underline).toBeFalsy();
  });

  it("draws Excel's diagonal borders across every selected cell, and a diagonal's button takes it off", async () => {
    let dialog = await open_format_cells(0, 1, 1, 2);
    let border = show_tab(dialog, "Border");
    choose(dialog, "Style", "dashed");
    press(border, "Diagonal up border");
    press(border, "Diagonal down border");
    await answerDialog(host, "OK");
    const crossed = { line: { style: "dashed" }, up: true, down: true };
    for (const [row, col] of [
      [0, 1],
      [1, 2],
    ] as const) {
      expect(cell(row, col).style?.borders?.diagonal).toMatchObject(crossed);
    }

    dialog = await open_format_cells(0, 1, 1, 2);
    border = show_tab(dialog, "Border");
    choose(dialog, "Style", "dashed");
    press(border, "Diagonal down border");
    await answerDialog(host, "OK");
    expect(cell(1, 2).style?.borders?.diagonal).toMatchObject({
      line: { style: "dashed" },
      up: true,
    });
    expect(cell(1, 2).style?.borders?.diagonal?.down).toBeFalsy();
  });

  it("fills with Excel's Pattern Style and with a Fill Effects gradient", async () => {
    let dialog = await open_format_cells();
    set_value(
      control(show_tab(dialog, "Fill"), "Pattern Style", HTMLButtonElement),
      "darkVertical",
    );
    await answerDialog(host, "OK");
    expect(cell(1, 1).style?.fill).toMatchObject({ pattern: { style: "darkVertical" } });

    dialog = await open_format_cells();
    press(show_tab(dialog, "Fill"), "Fill Effects…");
    // Fill Effects opens over Format Cells, which stays open under it.
    const effects = [...host.querySelectorAll<HTMLElement>(".sheetwrite-dialog")].at(-1);
    if (effects === undefined || effects === dialog) throw new Error("no Fill Effects dialog");
    const center = [...effects.querySelectorAll<HTMLInputElement>("input[type=radio]")].find(
      (radio) => radio.parentElement?.textContent === "From center",
    );
    if (!center) throw new Error("no From center shading style");
    center.click();
    press(effects, "OK");
    // Fill Effects' answer reaches Format Cells once it settles, as `answerDialog` waits for.
    await new Promise((resolve) => setTimeout(resolve, 0));
    await answerDialog(host, "OK");
    // The gradient replaces the pattern, as Excel's Fill Effects does.
    const middle = { left: 0.5, right: 0.5, top: 0.5, bottom: 0.5 };
    expect(cell(1, 1).style?.fill).toMatchObject({ gradient: { shape: { from: middle } } });
    expect(cell(1, 1).style?.fill).not.toHaveProperty("pattern");
  });
});

describe("Number tab categories", () => {
  it("make Excel's codes and read them back", () => {
    const base = { decimals: 2, thousands: false, parentheses: false, code: "" };
    const cases = [
      [{ ...base, category: "Number", thousands: true }, "#,##0.00"],
      [{ ...base, category: "Number", decimals: 0, parentheses: true }, "0_);(0)"],
      [{ ...base, category: "Currency", parentheses: true }, "$#,##0.00_);($#,##0.00)"],
      [{ ...base, category: "Percentage", decimals: 0 }, "0%"],
      [{ ...base, category: "Scientific" }, "0.00E+00"],
      [{ ...base, category: "Date", code: "d-mmm-yy" }, "d-mmm-yy"],
      [{ ...base, category: "Fraction", code: "# ??/16" }, "# ??/16"],
      [{ ...base, category: "Text", code: "@" }, "@"],
    ] as const;
    for (const [parts, code] of cases) {
      expect(numberFormatCode(parts)).toBe(code);
      expect(numberFormatParts(code)).toEqual(parts);
    }
    expect(numberFormatParts(undefined).category).toBe("General");
    expect(numberFormatParts('0.0 "kg"').category).toBe("Custom");
  });

  it("name the Number Format box for the number-format keys and the % and comma buttons, as Excel does", () => {
    const cases: [string, string][] = [
      ["$#,##0.00_);($#,##0.00)", "Currency"],
      ["0%", "Percentage"],
      ["#,##0.00", "Number"],
      ["d-mmm-yy", "Date"],
      ["h:mm AM/PM", "Time"],
      ["0.00E+00", "Scientific"],
      ["General", "General"],
      ["m/d/yyyy", "Short Date"],
      ['0.0 "kg"', "Custom"],
    ];
    for (const [code, label] of cases) expect(numberFormatLabel(code), code).toBe(label);
  });
});
