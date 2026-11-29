// What a sheet tab's menu opens: Excel's Tab Color palette, which shows in
// place of the menu's items and closes as the menu does (Escape, a press
// outside, or focus leaving it), and Excel's Move or Copy dialog. They load on
// first use.

import { dialogCheckbox, dialogListbox } from "./dialog-fields.js";
import { type DialogHost, openDialog } from "./dialog.js";
import type { SheetTabs } from "./sheet-tabs.js";
import type { SheetId } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";
import type { Grid } from "./types/grid.js";

/** Show the Tab Color palette of sheet `id` in its open menu. */
export function openTabColor(grid: Grid, tabs: SheetTabs, id: SheetId): void {
  const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === id);
  if (!sheet) return;
  const palette = create_tab_color_palette(grid, tabs, sheet);
  tabs.showPanel(id, palette);
  palette.querySelector<HTMLElement>("button")?.focus();
}

/** Excel's standard tab colors, in the order of its Tab Color palette. */
const TAB_COLORS: ReadonlyArray<readonly [name: string, color: string]> = [
  ["Dark Red", "#C00000"],
  ["Red", "#FF0000"],
  ["Orange", "#FFC000"],
  ["Yellow", "#FFFF00"],
  ["Light Green", "#92D050"],
  ["Green", "#00B050"],
  ["Light Blue", "#00B0F0"],
  ["Blue", "#0070C0"],
  ["Dark Blue", "#002060"],
  ["Purple", "#7030A0"],
];

/** A button whose text is its label edge child. */
function create_button(class_name: string, text: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = class_name;
  const label = document.createElement("span");
  label.className = "sheetwrite-label";
  label.textContent = text;
  button.append(label);
  return button;
}

/** Excel's Tab Color palette: the standard colors, then No Color. Arrow keys, Home and End move. */
function create_tab_color_palette(grid: Grid, tabs: SheetTabs, sheet: Sheet): HTMLElement {
  const palette = document.createElement("div");
  palette.className =
    "sheetwrite-menu sheetwrite-tab-menu sheetwrite-tab-panel sheetwrite-tab-colors";
  palette.setAttribute("role", "menu");
  palette.setAttribute("aria-label", "Tab color");
  // As in the sheet menu, a press must not move focus out and close it first.
  palette.addEventListener("mousedown", (event) => event.preventDefault());

  const choices: ReadonlyArray<readonly [name: string, color: string | null]> = [
    ...TAB_COLORS,
    ["No Color", null],
  ];
  const current = sheet.tabColor?.toUpperCase() ?? null;
  const swatches: HTMLButtonElement[] = [];
  for (const [name, color] of choices) {
    const swatch =
      color === null
        ? create_button("sheetwrite-button sheetwrite-tab-swatch-none", name)
        : document.createElement("button");
    if (color !== null) {
      swatch.type = "button";
      swatch.className = "sheetwrite-swatch";
      swatch.style.setProperty("--sheetwrite-swatch", color);
    }
    swatch.tabIndex = -1;
    swatch.title = name;
    swatch.setAttribute("role", "menuitemradio");
    swatch.setAttribute("aria-label", name);
    swatch.setAttribute("aria-checked", String(current === color));
    swatch.addEventListener("click", () =>
      tabs.performLifecycle(sheet.id, () => grid.setSheetTabColor(sheet.id, color), true),
    );
    swatches.push(swatch);
  }

  palette.addEventListener("keydown", (event) => {
    const index = swatches.indexOf(document.activeElement as HTMLButtonElement);
    const step =
      event.key === "ArrowRight" || event.key === "ArrowDown"
        ? 1
        : event.key === "ArrowLeft" || event.key === "ArrowUp"
          ? -1
          : 0;
    let next: number | null = step === 0 ? null : index + step;
    if (event.key === "Home") next = 0;
    else if (event.key === "End") next = swatches.length - 1;
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    swatches[(next + swatches.length) % swatches.length]!.focus();
  });
  palette.append(...swatches);
  return palette;
}

let dialog_count = 0;

/**
 * Excel's Move or Copy dialog for sheet `id`: "Before sheet:" lists the
 * visible sheets and "(move to end)", and "Create a copy" copies the sheet
 * instead of moving it. The copy is activated. The workbook is the only book,
 * so Excel's "To book" has no place here. Resolves once the dialog closes.
 */
export async function moveCopyDialog(
  dialogs: DialogHost,
  grid: Grid,
  tabs: SheetTabs,
  id: SheetId,
): Promise<null> {
  const sheets = grid.store.getWorkbook().sheets;
  if (!sheets.some((candidate) => candidate.id === id)) return null;
  const choices: (readonly [string, string])[] = [];
  for (const [index, candidate] of sheets.entries()) {
    if ((candidate.visibility ?? "visible") === "visible") {
      choices.push([String(index), candidate.name]);
    }
  }
  choices.push([String(sheets.length), "(move to end)"]);
  const before = dialogListbox(
    `sheetwrite-move-copy-${++dialog_count}`,
    "Before sheet:",
    choices,
    choices[0]?.[0] ?? String(sheets.length),
    // The choice is read on OK.
    () => {},
  );
  const copy = dialogCheckbox("Create a copy", false);
  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  body.append(before.element, copy.wrapper);

  const answer = await openDialog(dialogs, {
    title: "Move or Copy",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: before.list,
  }).result;
  if (answer !== "ok") return null;

  const target = Number(before.value());
  if (copy.input.checked) {
    const result = grid.copySheet(id, { index: target });
    if (result.status === "applied") grid.setActiveSheet(result.sheet);
    tabs.performLifecycle(id, () => result);
    return null;
  }
  const from = grid.store.getWorkbook().sheets.findIndex((candidate) => candidate.id === id);
  const to = from < target ? target - 1 : target;
  if (to !== from) tabs.performLifecycle(id, () => grid.moveSheet(id, to));
  return null;
}
