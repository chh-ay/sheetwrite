/**
 * Insert Function: Excel's dialog that finds a worksheet function by words or
 * by category and shows what it does. It loads on first use. The search
 * filters while typing, so it has no Go button.
 */

import type { DialogHost } from "./dialog-host.js";
import { h } from "./dom.js";
import { dropdown } from "./dropdown.js";
import { FUNCTION_FREQUENCY } from "./function-frequency.js";
import { signature } from "./functions/signature.js";
import type { FormulaFunctionMetadata } from "./functions/types.js";

const RECENT = "recent";
const ALL = "all";
const CUSTOM = "custom";

/** What Excel lists as most recently used before any function was used. */
const FIRST_RECENT = [
  "SUM",
  "AVERAGE",
  "IF",
  "HYPERLINK",
  "COUNT",
  "MAX",
  "SIN",
  "SUMIF",
  "PMT",
  "STDEV",
];

/** The functions chosen on this page, latest first, then Excel's first ten. */
let recent = FIRST_RECENT;

let dialog_serial = 0;

function category_of(fn: FormulaFunctionMetadata): string {
  return fn.category ?? CUSTOM;
}

/** The reference's words for a function that Excel keeps beside its successor, such as STDEV beside STDEV.S. */
const OLDER_FORM = "; the older form of ";

/**
 * How well `fn` answers the searched `words`: 0 by its name's start, 1 inside
 * its name, 2 when its description or category holds every word; null when it
 * does not answer. Names match without their dots, so FTEST finds F.TEST too.
 */
function match_rank(fn: FormulaFunctionMetadata, words: readonly string[]): number | null {
  const name = fn.name.toLowerCase().replaceAll(".", "");
  const joined = words.join("").replaceAll(".", "");
  if (name.startsWith(joined)) return 0;
  if (name.includes(joined)) return 1;

  const text = `${fn.name} ${name} ${fn.description} ${fn.category ?? ""}`.toLowerCase();
  return words.every((word) => text.includes(word)) ? 2 : null;
}

/**
 * The functions the dialog lists for a search, or for a category while the
 * search is empty. Among those that answer a search equally well, older forms
 * come last, and the functions workbooks call most often come first: ROUND
 * before CEILING.PRECISE for "rounds a number".
 */
function listed_functions(
  functions: readonly FormulaFunctionMetadata[],
  search: string,
  category: string,
): FormulaFunctionMetadata[] {
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0 && category === RECENT) {
    return recent.flatMap((name) => functions.find((fn) => fn.name === name) ?? []);
  }

  const by_name = [...functions].sort((left, right) => (left.name < right.name ? -1 : 1));
  if (words.length === 0) {
    return category === ALL ? by_name : by_name.filter((fn) => category_of(fn) === category);
  }

  // Equal entries keep their order from A to Z.
  return by_name
    .flatMap((fn) => {
      const rank = match_rank(fn, words);
      const older = fn.description.includes(OLDER_FORM) ? 1 : 0;
      return rank === null ? [] : [{ fn, rank, older, calls: FUNCTION_FREQUENCY[fn.name] ?? 0 }];
    })
    .sort(
      (left, right) =>
        left.rank - right.rank || left.older - right.older || right.calls - left.calls,
    )
    .map(({ fn }) => fn);
}

/** Ask for a function; null when the user cancels. */
export async function insertFunctionDialog(
  host: DialogHost,
  functions: readonly FormulaFunctionMetadata[],
): Promise<FormulaFunctionMetadata | null> {
  const id = `sheetwrite-insert-function-${++dialog_serial}`;
  const titles = [...new Set(functions.flatMap((fn) => fn.category ?? []))].sort();
  const has_custom = functions.some((fn) => fn.category === undefined);
  const category = dropdown(
    [
      [RECENT, "Most Recently Used"],
      [ALL, "All"],
      ...titles.map((title) => [title, title] as const),
      ...(has_custom ? [[CUSTOM, "Custom"] as const] : []),
    ],
    RECENT,
  );
  const search = h("input", {
    type: "search",
    class: "sheetwrite-dialog-control sheetwrite-input",
    placeholder: "Name, or what it should do",
    autocomplete: "off",
    spellcheck: false,
  });

  const syntax = h("p", "sheetwrite-insert-function-syntax");
  const description = h("p", "sheetwrite-insert-function-description");
  const about = h("div", { id: `${id}-about`, role: "status" }, syntax, description);
  const list_slot = h("div", "sheetwrite-insert-function-list");

  let shown: readonly FormulaFunctionMetadata[] = [];
  let chosen: FormulaFunctionMetadata | null = null;
  const choose = (name: string): void => {
    chosen = shown.find((fn) => fn.name === name) ?? null;
    syntax.textContent = chosen === null ? "No function matches." : signature(chosen);
    description.textContent = chosen?.description ?? "";
  };

  const refresh = (): void => {
    shown = listed_functions(functions, search.value, category.value);
    const first = shown[0]?.name ?? "";
    const rows = shown.map((fn) => [fn.name, fn.name] as const);
    const list = host.code.dialogListbox(id, "Select a function", rows, first, choose);
    list_slot.replaceChildren(list.element);
    choose(first);
  };

  const body = h(
    "div",
    "sheetwrite-dialog-section",
    host.code.dialogField("Search for a function", search),
    host.code.dialogField("Or select a category", category),
    list_slot,
    about,
  );
  refresh();

  // Down goes on to the list, whose own keys take over.
  search.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowDown") return;
    event.preventDefault();
    list_slot.querySelector<HTMLElement>("[role=listbox]")?.focus();
  });

  const dialog = host.code.openDialog(host, {
    title: "Insert Function",
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: search,
    keepsEdit: true,
  });

  const ok = dialog.element.querySelector<HTMLButtonElement>(".sheetwrite-dialog-default");
  const update = (): void => {
    refresh();
    if (ok !== null) ok.disabled = chosen === null;
  };
  search.addEventListener("input", () => {
    // A search looks through every category, and the field says so.
    category.value = ALL;
    update();
  });
  category.addEventListener("change", () => {
    search.value = "";
    update();
  });
  list_slot.addEventListener("dblclick", (event) => {
    const is_row = event.target instanceof Element && event.target.closest("[role=option]");
    if (is_row && chosen !== null) dialog.close("ok");
  });

  const answer = await dialog.result;
  if (answer !== "ok" || chosen === null) return null;

  const { name } = chosen;
  recent = [name, ...recent.filter((other) => other !== name)].slice(0, FIRST_RECENT.length);
  return chosen;
}
