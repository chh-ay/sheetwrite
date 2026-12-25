/**
 * The tables of a type's rows (scripts/docs-api-types.ts writes them). A row
 * opens in place, the selected row stands in the formula bar as TypeScript,
 * and a link to a row inside another opens the rows around it. Where the bar
 * searches the rows instead, it leaves those that match. All rows are in the
 * page from the start: without script the stylesheet shows them open, and the
 * browser's own search finds the text of a closed one and opens it.
 */
import { fragmentId } from "./fragment.js";

const TABLE = "table.api-type";
const ROW = "tr.api-row";
const REST = "tr.api-row-rest";

function rows_in(table: HTMLElement, id: string): NodeListOf<HTMLElement> {
  return table.querySelectorAll<HTMLElement>(`tr[data-in="${CSS.escape(id)}"]`);
}

/** What a row says when it is open. Closed, it takes no room, but the browser's search looks into it. */
function show_rest(rest: HTMLElement, is_shown: boolean): void {
  const text = rest.querySelector(":scope > td > div");
  if (is_shown) {
    text?.removeAttribute("hidden");
    rest.removeAttribute("aria-hidden");
  } else {
    text?.setAttribute("hidden", "until-found");
    rest.setAttribute("aria-hidden", "true");
  }
}

function open_row(table: HTMLElement, row: HTMLElement, is_open: boolean): void {
  row.toggleAttribute("data-open", is_open);
  row.querySelector(".api-row__open")?.setAttribute("aria-expanded", String(is_open));
  for (const inner of rows_in(table, row.id)) {
    if (inner.matches(REST)) {
      show_rest(inner, is_open);
      continue;
    }
    inner.toggleAttribute("data-closed", !is_open);
    if (!is_open && inner.hasAttribute("data-open")) open_row(table, inner, false);
  }
}

/** The formula bar shows the selected row; lib/shell.ts writes the section being read into it otherwise. */
function show_in_bar(row: HTMLElement | undefined): void {
  const bar = document.querySelector<HTMLElement>(".sw-formula-bar");
  if (bar === null || bar.querySelector("[data-find-row]") !== null) return;
  const name = bar.querySelector("[data-bar-name]");
  const text = bar.querySelector("[data-bar-text]");
  bar.toggleAttribute("data-holds-row", row !== undefined);
  // Without a row, the next scroll writes the section being read again.
  if (row === undefined) window.dispatchEvent(new Event("scroll"));
  if (name === null || text === null || row === undefined) return;
  name.textContent = row.querySelector("th")?.textContent ?? "";
  text.textContent = row.dataset.plain ?? "";
}

function select_row(row: HTMLElement | undefined): void {
  const selected = document.querySelector(`${ROW}[data-selected]`);
  if (selected === (row ?? null)) return;
  selected?.removeAttribute("data-selected");
  row?.setAttribute("data-selected", "");
  show_in_bar(row);
}

function open_around(table: HTMLElement, row: HTMLElement): void {
  for (let id = row.dataset.in; id !== undefined;) {
    const outer = document.getElementById(id);
    if (outer === null) return;
    open_row(table, outer, true);
    id = outer.dataset.in;
  }
}

/** A link to a row opens the rows around it, and the row itself. */
function follow_fragment(): void {
  const id = fragmentId(window.location.hash);
  const row = id ? document.getElementById(id)?.closest<HTMLElement>(ROW) : undefined;
  const table = row?.closest<HTMLElement>(TABLE);
  if (!row || !table) return;
  open_around(table, row);
  if (row.hasAttribute("data-opens")) open_row(table, row, true);
  select_row(row);
}

/** The browser's search found text in a closed row. */
function handle_before_match(event: Event): void {
  if (!(event.target instanceof Element)) return;
  const outer = event.target.closest<HTMLElement>(REST)?.dataset.in;
  const row = outer === undefined ? null : document.getElementById(outer);
  const table = row?.closest<HTMLElement>(TABLE);
  if (!row || !table) return;
  open_around(table, row);
  open_row(table, row, true);
}

function handle_click(event: MouseEvent): void {
  if (!(event.target instanceof Element)) return;
  const table = event.target.closest<HTMLElement>(TABLE);
  if (table === null) return;
  const all = event.target.closest<HTMLElement>(".api-type__all");
  if (all !== null) {
    const is_open = !all.hasAttribute("data-open");
    all.toggleAttribute("data-open", is_open);
    all.setAttribute("aria-label", is_open ? "Close all rows" : "Open all rows");
    for (const row of table.querySelectorAll<HTMLElement>(`${ROW}[data-level="0"][data-opens]`)) {
      open_row(table, row, is_open);
    }
    return;
  }
  const row = event.target.closest<HTMLElement>(ROW);
  // A link leads on; text a reader is selecting is not a click.
  if (row === null || event.target.closest("td a") !== null) return;
  if (getSelection()?.isCollapsed === false) return;
  if (row.hasAttribute("data-opens")) open_row(table, row, !row.hasAttribute("data-open"));
  select_row(row);
}

function handle_focus_in(event: FocusEvent): void {
  if (!(event.target instanceof Element) || !event.target.matches(":focus-visible")) return;
  const row = event.target.closest<HTMLElement>(ROW);
  if (row !== null) select_row(row);
}

function handle_key_down(event: KeyboardEvent): void {
  if (event.key === "Escape") select_row(undefined);
}

/** Leaves the rows whose name or sentence has every word, and the groups that still have rows. */
function find_rows(table: HTMLElement, field: HTMLInputElement): void {
  const words = field.value.toLowerCase().split(/\s+/).filter(Boolean);
  let shown = 0;
  for (const body of table.querySelectorAll("tbody")) {
    let shown_here = 0;
    for (const row of body.querySelectorAll<HTMLElement>(`${ROW}[data-level="0"]`)) {
      const text = row.textContent.toLowerCase();
      const is_match = words.every((word) => text.includes(word));
      if (!is_match) open_row(table, row, false);
      row.hidden = !is_match;
      if (is_match) shown_here += 1;
    }
    body.hidden = shown_here === 0;
    shown += shown_here;
  }
  const count = document.querySelector("[data-row-count]");
  if (count !== null) count.textContent = String(shown);
  // The first match, when the reader searches from further down.
  if (table.getBoundingClientRect().top < 0) table.scrollIntoView();
}

function install_row_search(): void {
  const field = document.querySelector<HTMLInputElement>("[data-find-row]");
  const table = document.querySelector<HTMLElement>(TABLE);
  if (field === null || table === null) return;
  field.addEventListener("input", () => find_rows(table, field));
  // A row that a link leads to must be there.
  window.addEventListener("hashchange", () => {
    if (field.value === "") return;
    field.value = "";
    find_rows(table, field);
    follow_fragment();
  });
}

export function installTypeTables(): void {
  for (const rest of document.querySelectorAll<HTMLElement>(`${TABLE} ${REST}`)) {
    show_rest(rest, false);
    rest.removeAttribute("data-closed");
  }
  install_row_search();
  document.addEventListener("click", handle_click);
  document.addEventListener("focusin", handle_focus_in);
  document.addEventListener("keydown", handle_key_down);
  document.addEventListener("beforematch", handle_before_match);
  window.addEventListener("hashchange", follow_fragment);
  follow_fragment();
}
