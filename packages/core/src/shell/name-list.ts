// The name box's list: the defined names and tables it can go to, as Excel's
// arrow shows them. Loads when the arrow or Alt+Down first opens it.

import { h } from "../dom.js";
import { floatUnder } from "../float-under.js";
import { listStep } from "../list-step.js";
import { leave } from "../motion.js";
import { NAME_ORDER } from "../name-key.js";
import type { Grid } from "../types/grid.js";
import { definedRange } from "./defined-range.js";

/** Names Page Up and Page Down move past, and the rows shell.css shows at most. */
const PAGE_NAMES = 10;

/** Rows drawn above and below the ones in view. */
const OVERSCAN = 4;

let list_serial = 0;

export interface NameListOptions {
  /** The box the list opens under. */
  readonly anchor: HTMLElement;
  /** The text field that keeps the keys and names the active row. */
  readonly field: HTMLInputElement;
  readonly grid: Grid;
  readonly host: HTMLElement;
  /** The keys moved to `name`. */
  readonly onMove: (name: string) => void;
  readonly onPick: (name: string) => void;
  /** The list closed: a pick, a press outside, or its box moved away. */
  readonly onClose: () => void;
}

export interface NameList {
  /** Whether the list used the key: a move, or Enter on a row the keys moved to. */
  keyDown(event: KeyboardEvent): boolean;
  close(): void;
}

/**
 * What the list shows, as Excel's does: the workbook's names and the active
 * sheet's own from A to Z, then the tables from A to Z. A name for anything
 * but one range, such as a constant, is left out.
 */
function listed_names(grid: Grid): string[] {
  const { namedRanges: definitions = [], sheets } = grid.store.getWorkbook();
  const active = grid.getActiveSheet();
  const names = new Set<string>();

  for (const definition of definitions) {
    const { name, scope } = definition;
    if (scope !== undefined && scope !== active) continue;
    if (definedRange(definition, sheets, active) !== null) names.add(name);
  }

  const tables = sheets.flatMap((sheet) => sheet.tables ?? []).map((table) => table.name);
  return [
    ...[...names].sort(NAME_ORDER.compare),
    ...tables.sort(NAME_ORDER.compare).filter((name) => !names.has(name)),
  ];
}

/** The name that takes the most room in `font`. */
function widest_name(names: readonly string[], font: string): string {
  const context = h("canvas").getContext("2d");
  if (context !== null) context.font = font;

  let widest = "";
  let width = -1;
  for (const name of names) {
    const name_width = context?.measureText(name).width ?? name.length;
    if (name_width <= width) continue;

    widest = name;
    width = name_width;
  }
  return widest;
}

export function openNameList(options: NameListOptions): NameList {
  const { anchor, field, grid, host, onMove: on_move, onPick: on_pick } = options;
  const id = `sheetwrite-name-list-${++list_serial}`;
  const names = listed_names(grid);

  // Only the rows near the visible ones are drawn, so this row, which has no
  // height, keeps the list as wide as its widest name.
  const widest = h(
    "div",
    { class: "sheetwrite-row sheetwrite-name-list-widest", "aria-hidden": "true" },
    h("span", "sheetwrite-label", widest_name(names, getComputedStyle(field).font)),
  );
  const rows = h("div", "sheetwrite-name-list-rows", widest);
  rows.style.setProperty("--sheetwrite-rows", String(names.length));

  const list = h(
    "div",
    {
      id,
      class: "sheetwrite-menu sheetwrite-name-list sheetwrite-scope",
      role: "listbox",
      "aria-label": "Names and tables",
      "data-motion": "grow",
    },
    names.length > 0 ? rows : h("div", "sheetwrite-name-list-empty", "No names or tables"),
  );

  let active = -1;
  let open = true;

  /** A row's height, which shell.css sets; 0 without layout. */
  const row_height = (): number => rows.offsetHeight / names.length;

  const option = (name: string, index: number, top: number): HTMLElement => {
    const row = h(
      "div",
      {
        id: `${id}-${index}`,
        class: "sheetwrite-row",
        role: "option",
        "aria-posinset": String(index + 1),
        "aria-selected": String(index === active),
        "aria-setsize": String(names.length),
        "data-index": String(index),
        style: { top: `${top}px` },
      },
      h("span", "sheetwrite-label", name),
    );
    row.toggleAttribute("data-active", index === active);
    return row;
  };

  /** Draws the rows in view and a few around them. */
  const render = (): void => {
    if (names.length === 0) return;

    const height = row_height();
    const in_view = height > 0 ? Math.floor(list.scrollTop / height) : 0;
    const count = height > 0 ? Math.ceil(list.clientHeight / height) : PAGE_NAMES;
    const first = Math.max(0, in_view - OVERSCAN);
    const drawn = names
      .slice(first, in_view + count + OVERSCAN)
      .map((name, offset) => option(name, first + offset, (first + offset) * height));
    rows.replaceChildren(widest, ...drawn);
  };

  /** Scrolls the list just far enough to show the active row. */
  const show_active = (): void => {
    const height = row_height();
    const top = active * height;
    const below = top + height + 2 * rows.offsetTop - list.clientHeight;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (below > list.scrollTop) list.scrollTop = below;
  };

  const close = (): void => {
    if (!open) return;
    open = false;
    listening.abort();
    field.setAttribute("aria-expanded", "false");
    field.removeAttribute("aria-controls");
    field.removeAttribute("aria-activedescendant");

    leave(list, () => list.remove());
    options.onClose();
  };

  const pick = (index: number): void => {
    const name = names[index];
    if (name === undefined) return;

    close();
    on_pick(name);
  };

  // A press keeps the focus where it is; WebKit drops a tap's click when its
  // pointerdown is cancelled, so the mousedown is.
  list.addEventListener("mousedown", (event) => event.preventDefault());
  list.addEventListener("click", (event) => {
    const row = event.target instanceof Element ? event.target.closest("[role=option]") : null;
    if (row instanceof HTMLElement) pick(Number(row.dataset.index));
  });

  const listening = floatUnder(anchor, list, host, close);
  render();
  list.addEventListener("scroll", render, { signal: listening.signal });
  field.setAttribute("aria-expanded", "true");
  field.setAttribute("aria-controls", id);

  return {
    close,
    keyDown(event) {
      if (event.key === "Enter" && active >= 0) {
        pick(active);
        return true;
      }

      const next = listStep(event.key, active, names.length, { wrap: false, page: PAGE_NAMES });
      const name = next === null ? undefined : names[next];
      if (next === null || name === undefined) return false;

      active = next;
      show_active();
      render();
      field.setAttribute("aria-activedescendant", `${id}-${active}`);
      on_move(name);
      return true;
    },
  };
}
