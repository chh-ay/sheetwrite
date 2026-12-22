// The name box's list: the defined names and tables it can go to, as Excel's
// arrow shows them. Loads when the arrow or Alt+Down first opens it.

import { h } from "../dom.js";
import { floatUnder } from "../float-under.js";
import { listStep } from "../list-step.js";
import { showInSurface } from "../menu-surface.js";
import { leave } from "../motion.js";

/** Names Page Up and Page Down move past. */
const PAGE_NAMES = 10;

let list_serial = 0;

export interface NameListOptions {
  /** The box the list opens under. */
  readonly anchor: HTMLElement;
  /** The text field that keeps the keys and names the active row. */
  readonly field: HTMLInputElement;
  readonly host: HTMLElement;
  readonly names: readonly string[];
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

export function openNameList(options: NameListOptions): NameList {
  const { anchor, field, host, names, onMove: on_move, onPick: on_pick } = options;
  const id = `sheetwrite-name-list-${++list_serial}`;

  const rows: readonly HTMLElement[] = names.map((name, index) =>
    h(
      "div",
      { id: `${id}-${index}`, class: "sheetwrite-row", role: "option", "aria-selected": "false" },
      h("span", "sheetwrite-label", name),
    ),
  );
  const content =
    rows.length > 0 ? rows : [h("div", "sheetwrite-name-list-empty", "No names or tables")];

  const list = h(
    "div",
    {
      id,
      class: "sheetwrite-menu sheetwrite-name-list sheetwrite-scope",
      role: "listbox",
      "aria-label": "Names and tables",
      "data-motion": "grow",
    },
    ...content,
  );

  let active = -1;
  let open = true;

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
    if (row instanceof HTMLElement) pick(rows.indexOf(row));
  });

  const listening = floatUnder(anchor, list, host, close);
  field.setAttribute("aria-expanded", "true");
  field.setAttribute("aria-controls", id);

  return {
    close,
    keyDown(event) {
      if (event.key === "Enter" && active >= 0) {
        pick(active);
        return true;
      }

      const next = listStep(event.key, active, rows.length, { wrap: false, page: PAGE_NAMES });
      const row = next === null ? undefined : rows[next];
      const name = next === null ? undefined : names[next];
      if (next === null || row === undefined || name === undefined) return false;

      const previous = rows[active];
      if (previous !== undefined) {
        previous.removeAttribute("data-active");
        previous.setAttribute("aria-selected", "false");
      }

      active = next;
      row.dataset.active = "";
      row.setAttribute("aria-selected", "true");
      field.setAttribute("aria-activedescendant", row.id);

      showInSurface(list, row);
      on_move(name);
      return true;
    },
  };
}
