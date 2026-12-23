/**
 * Data › Custom Sort: Excel's Sort dialog for the selection or the current
 * region around the active cell. Each level is a column and an order; Add,
 * Delete and Copy Level act after or on the selected level, and "My data has
 * headers" keeps the first row in place and names the columns by it. OK runs
 * one grid operation, so history and sync see one change. The module loads
 * the first time the command runs.
 *
 * Order › Custom List… opens Custom Lists (custom-lists-dialog.ts); the list
 * it chooses joins the level's orders with its reverse, as in Excel
 * 16.0.20625, and stays with the level when its column changes.
 *
 * The engine sorts by cell value only, case-insensitively and top to bottom,
 * so Sort On offers Cell Values alone and Options… has no Case sensitive or
 * Orientation choice. It holds the view-only sort instead.
 */

import { colToA1 } from "./a1.js";
import { type CellCommandsHost, selectedRegion } from "./cell-commands.js";
import { cellLook } from "./cell-look.js";
import { customListsDialog, type CustomListsDialogHost } from "./custom-lists-dialog.js";
import type { CustomList } from "./custom-lists.js";
import { readRowValues } from "./data-window-reads.js";
import type { DialogHost } from "./dialog-host.js";
import { h } from "./dom.js";
import { type Dropdown, type DropdownOption, dropdown } from "./dropdown.js";
import { nestedDialogHost } from "./nested-dialog-host.js";
import { numberFormatDateKind } from "./number-format-kind.js";
import { looksLikeHeader } from "./sort-target.js";
import type { SortKey } from "./types/document.js";
import type { ApplyTransactionResult } from "./types/transaction.js";

/** What the command reads and changes in the grid that runs it. */
export interface SortDialogHost {
  readonly dialogs: DialogHost;
  readonly cells: CellCommandsHost;
  /** Sorts what the grid shows, not the cells. */
  readonly sortView: (keys: readonly SortKey[]) => ApplyTransactionResult;
  /** The user's custom lists, which Custom Lists shows and changes. */
  readonly lists: Omit<CustomListsDialogHost, "dialogs">;
}

/**
 * One sort level: a column of the range, or -1 before one is chosen, an
 * order, and the custom list it sorts by, if any.
 */
interface SortLevel {
  col: number;
  ascending: boolean;
  list: CustomList | null;
}

/** Excel allows 64 sort levels. */
const MAX_LEVELS = 64;
const ASCENDING = "ascending";
const DESCENDING = "descending";
/** A level's custom list in its order, and reversed. */
const LIST_ASCENDING = "list-ascending";
const LIST_DESCENDING = "list-descending";
/** Order › Custom List…, which opens Custom Lists and is never the level's order. */
const CUSTOM_LIST = "custom-list";
const TEXT_ORDERS: readonly DropdownOption[] = [
  [ASCENDING, "A to Z"],
  [DESCENDING, "Z to A"],
];
const NUMBER_ORDERS: readonly DropdownOption[] = [
  [ASCENDING, "Smallest to Largest"],
  [DESCENDING, "Largest to Smallest"],
];
const DATE_ORDERS: readonly DropdownOption[] = [
  [ASCENDING, "Oldest to Newest"],
  [DESCENDING, "Newest to Oldest"],
];
const SORT_ON: readonly DropdownOption[] = [["values", "Cell Values"]];
/** Excel's messages. */
const NO_COLUMN =
  "All sort criteria must have a column specified. Check the selected sort criteria and try again.";
const NOT_SORTED = "The sort couldn't be applied.";

let dialog_count = 0;

/** Why `outcome` sorted nothing, or null when it sorted or had nothing to move. */
function refusal(outcome: ApplyTransactionResult): string | null {
  if (outcome.status === "rejected") return outcome.issues[0]?.message ?? NOT_SORTED;
  if (outcome.status === "noop" && outcome.reason !== "empty") return NOT_SORTED;
  return null;
}

/** Run Data › Custom Sort for the selection of the grid behind `host`. */
export function sortDialogCommand(host: SortDialogHost): void {
  const { cells } = host;
  if (cells.style.readOnly()) return;
  const range = selectedRegion(cells);
  if (range === null) return;

  const id = `sheetwrite-sort-${++dialog_count}`;
  const store = cells.style.store;
  const width = range.end.col - range.start.col + 1;
  const levels: SortLevel[] = [{ col: -1, ascending: true, list: null }];
  let selected = 0;
  // The column choices and each column's orders, for the header choice.
  let columns: DropdownOption[] = [];
  let column_orders: (readonly DropdownOption[])[] = [];

  const body = h("div", "sheetwrite-sort-dialog");
  const toolbar = h("div", "sheetwrite-sort-toolbar sheetwrite-dialog-actions");
  const tool = (label: string, run: () => void): HTMLButtonElement => {
    const button = h("button", { type: "button", class: "sheetwrite-button" }, label);
    button.addEventListener("click", run);
    toolbar.append(button);
    return button;
  };
  const { code } = host.dialogs;
  const headers = code.dialogCheckbox("My data has headers", looksLikeHeader(store, range));

  const view_only = code.dialogCheckbox("Sort view only (cells keep their rows)", false);
  const options = h(
    "fieldset",
    { id: `${id}-options`, class: "sheetwrite-dialog-group", hidden: true },
    h("legend", "sheetwrite-dialog-heading", "Sort Options"),
    view_only.wrapper,
  );

  const head_row = h("tr", null, h("td"));
  for (const [key, label] of [
    ["column", "Column"],
    ["on", "Sort On"],
    ["order", "Order"],
  ] as const) {
    head_row.append(h("th", { id: `${id}-${key}`, scope: "col" }, label));
  }
  const rows = h("tbody");
  const table = h("table", "sheetwrite-sort-levels", h("thead", null, head_row), rows);

  const status = h("p", { class: "sheetwrite-dialog-error", role: "alert" });

  // The header row's text names the columns. The first data row tells dates
  // (a date column, or a number shown in a date format, the cell's own before
  // its column's), which sort Oldest to Newest, from other numbers, Smallest
  // to Largest, and from text, A to Z.
  const read_columns = (): void => {
    const span = (row: number) => ({
      sheet: range.sheet,
      row,
      startCol: range.start.col,
      endCol: range.end.col,
    });
    const has_header = headers.input.checked && !view_only.input.checked;
    const names = has_header ? readRowValues(store, span(range.start.row)) : [];
    const first_row = range.start.row + (has_header ? 1 : 0);
    const first = first_row <= range.end.row ? readRowValues(store, span(first_row)) : [];
    const sheet_columns = cells.style.sheet().columns;
    columns = [];
    column_orders = [];
    for (let offset = 0; offset < width; offset++) {
      const col = range.start.col + offset;
      const name = names[offset];
      const label =
        name === null || name === undefined || name === ""
          ? `Column ${colToA1(col)}`
          : String(name);
      columns.push([String(col), label]);
      if (typeof first[offset] !== "number") {
        column_orders.push(TEXT_ORDERS);
        continue;
      }
      const column = sheet_columns[col];
      const { style } = store.getCell({ sheet: range.sheet, row: first_row, col });
      const { numberFormat: format } = cellLook(column, style);
      const date = column?.type === "date" || numberFormatDateKind(format) === "date";
      column_orders.push(date ? DATE_ORDERS : NUMBER_ORDERS);
    }
  };

  // A level's orders: its column's two, its custom list both ways, then Custom List….
  const orders = (level: SortLevel): readonly DropdownOption[] => [
    ...(column_orders[level.col - range.start.col] ?? TEXT_ORDERS),
    ...(level.list === null
      ? []
      : ([
          [LIST_ASCENDING, level.list.join(", ")],
          [LIST_DESCENDING, [...level.list].reverse().join(", ")],
        ] as const)),
    [CUSTOM_LIST, "Custom List…"],
  ];
  const order_of = (level: SortLevel): string => {
    if (level.list === null) return level.ascending ? ASCENDING : DESCENDING;
    return level.ascending ? LIST_ASCENDING : LIST_DESCENDING;
  };

  // Custom Lists opens over the Sort dialog, which closes it as it closes.
  const closers = new Set<() => void>();
  const pick_list = (level: SortLevel, order: Dropdown): void => {
    const dialogs = {
      ...nestedDialogHost(host.dialogs, closers, () => order.focus()),
      code: host.dialogs.code,
    };
    void customListsDialog({ ...host.lists, dialogs }, level.list).then((list) => {
      if (list === null) return;
      level.list = list;
      level.ascending = true;
      order.setOptions(orders(level), LIST_ASCENDING);
    });
  };

  const show_selected = (): void => {
    for (const [index, row] of [...rows.children].entries()) {
      row.setAttribute("aria-current", String(index === selected));
    }
    remove.disabled = selected < 0;
    copy.disabled = selected < 0 || levels.length >= MAX_LEVELS;
    add.disabled = levels.length >= MAX_LEVELS;
    // A level button that can no longer act hands its focus to Add Level, as
    // a disabled button would drop it out of the dialog.
    const active = body.ownerDocument.activeElement;
    if (active instanceof HTMLButtonElement && active.disabled) {
      (add.disabled ? more : add).focus();
    }
  };

  const draw = (): void => {
    rows.replaceChildren(
      ...levels.map((level, index) => {
        const label = h(
          "th",
          { id: `${id}-level-${index}`, scope: "row" },
          index === 0 ? "Sort by" : "Then by",
        );
        const named = (control: HTMLElement, key: string): HTMLTableCellElement => {
          control.setAttribute("aria-labelledby", `${label.id} ${id}-${key}`);
          return h("td", null, control);
        };
        const order = dropdown(orders(level), order_of(level));
        order.addEventListener("change", () => {
          const value = order.value;
          if (value === CUSTOM_LIST) {
            order.value = order_of(level);
            pick_list(level, order);
            return;
          }
          level.ascending = value === ASCENDING || value === LIST_ASCENDING;
          if (value === ASCENDING || value === DESCENDING) {
            level.list = null;
            order.setOptions(orders(level), value);
          }
        });
        const column = dropdown(columns, level.col < 0 ? "" : String(level.col));
        column.addEventListener("change", () => {
          level.col = Number(column.value);
          order.setOptions(orders(level), order.value);
          status.textContent = "";
        });
        const row = h(
          "tr",
          "sheetwrite-sort-level",
          label,
          named(column, "column"),
          named(dropdown(SORT_ON, "values"), "on"),
          named(order, "order"),
        );
        // The level a press or the focus is in is the one Delete and Copy act on.
        const select = (): void => {
          selected = index;
          show_selected();
        };
        row.addEventListener("pointerdown", select);
        row.addEventListener("focusin", select);
        return row;
      }),
    );
    show_selected();
  };

  // Add Level and Copy Level put the new level under the selected one and select it.
  const insert = (level: SortLevel): void => {
    selected = selected < 0 ? levels.length : selected + 1;
    levels.splice(selected, 0, level);
    status.textContent = "";
    draw();
  };
  const add = tool("Add Level", () => insert({ col: -1, ascending: true, list: null }));
  const remove = tool("Delete Level", () => {
    levels.splice(selected, 1);
    selected = Math.min(selected, levels.length - 1);
    status.textContent = "";
    draw();
  });
  const copy = tool("Copy Level", () => {
    const level = levels[selected];
    if (level) insert({ ...level });
  });
  const more = tool("Options…", () => {
    options.hidden = !options.hidden;
    more.setAttribute("aria-expanded", String(!options.hidden));
  });
  more.setAttribute("aria-expanded", "false");
  more.setAttribute("aria-controls", options.id);
  toolbar.append(headers.wrapper);

  const relabel = (): void => {
    read_columns();
    draw();
  };
  headers.input.addEventListener("change", relabel);
  // A view sort orders the sheet's rows as shown, whatever the range's first row.
  view_only.input.addEventListener("change", () => {
    headers.input.disabled = view_only.input.checked;
    relabel();
  });

  body.append(toolbar, options, table, status);
  read_columns();
  draw();

  const dialog = code.openDialog(host.dialogs, {
    title: "Sort",
    size: "large",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: rows.querySelector<HTMLElement>("[role=combobox]") ?? add,
    accept: () => {
      const blank = levels.findIndex((level) => level.col < 0);
      const repeated = levels.findIndex(
        (level, index) => levels.findIndex((other) => other.col === level.col) !== index,
      );
      const wrong = blank >= 0 ? blank : repeated;
      if (wrong >= 0) {
        const column = columns[(levels[wrong]?.col ?? 0) - range.start.col]?.[1] ?? "";
        // Excel 16.0.20625's wording, two spaces included.
        status.textContent =
          blank >= 0
            ? NO_COLUMN
            : `${column} is being sorted by values more than once.  Delete the duplicate sort criteria and try again.`;
        rows.children[wrong]?.querySelector<HTMLElement>("[role=combobox]")?.focus();
        return false;
      }
      if (levels.length === 0) return true;
      const keys = levels.map(({ col, ascending, list }): SortKey =>
        list === null ? { col, ascending } : { col, ascending, customList: list },
      );
      const grid = cells.grid;
      const outcome = view_only.input.checked
        ? host.sortView(keys)
        : grid.sortRange(range, keys, { hasHeader: headers.input.checked });
      const message = refusal(outcome);
      status.textContent = message ?? "";
      return message === null;
    },
  });
  void dialog.result.then(() => {
    for (const close of closers) close();
  });
}
