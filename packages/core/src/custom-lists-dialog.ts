// Excel's Custom Lists dialog, which the Sort dialog's Order › Custom List…
// opens, as Excel 16.0.20625 shows it: NEW LIST, the built-in day and month
// lists and the user's lists on the left, the selected list's entries on the
// right, one per line, with Add and Delete. Built-in lists are read only.
// Add and Delete change the user's lists at once, as Excel's do; OK chooses
// the selected list, and on NEW LIST adds the typed entries first.

import { BUILT_IN_CUSTOM_LISTS, type CustomList } from "./custom-lists.js";
import type { DialogHost } from "./dialog-host.js";
import { h } from "./dom.js";
import { nestedDialogHost } from "./nested-dialog-host.js";

/** What the dialog reads and changes. */
export interface CustomListsDialogHost {
  /** A host nested in the Sort dialog, so opening this one keeps the Sort dialog open. */
  readonly dialogs: DialogHost;
  /** The user's lists, without Excel's built-in ones. */
  readonly user: () => readonly CustomList[];
  /** Replace the user's lists. */
  readonly change: (lists: readonly CustomList[]) => void;
}

/** The listbox value of NEW LIST; a list's value is its index in all lists. */
const NEW_LIST = "new";
/** Excel's cell text limit; no list needs more. */
const ENTRIES_MAX_LENGTH = 32_767;
/** Excel's words. */
const DELETE_WARNING = "List will be permanently deleted.";
const ENTER_NOTE = "Press Enter to separate list entries.";

let dialog_count = 0;

/**
 * Open Custom Lists with `selected` chosen, or NEW LIST when it is null or
 * no longer a list. Resolves to the list OK chooses, or to null for Cancel
 * and for OK on an empty NEW LIST, which leave the sort level's order as it
 * was.
 */
export async function customListsDialog(
  host: CustomListsDialogHost,
  selected: CustomList | null,
): Promise<CustomList | null> {
  const { code } = host.dialogs;
  const id = `sheetwrite-custom-lists-${++dialog_count}`;
  let user = [...host.user()];
  const lists = (): readonly CustomList[] => [...BUILT_IN_CUSTOM_LISTS, ...user];
  const selected_key = selected?.join("\n");
  let chosen = lists().findIndex((list) => list.join("\n") === selected_key);

  const entries = code.dialogTextBox("", ENTRIES_MAX_LENGTH, true);
  entries.id = `${id}-entries`;
  const add = h("button", { type: "button", className: "sheetwrite-button" }, "Add");
  const remove = h("button", { type: "button", className: "sheetwrite-button" }, "Delete");
  const list_slot = h("div", "sheetwrite-custom-lists-names");
  const is_built_in = (): boolean => chosen >= 0 && chosen < BUILT_IN_CUSTOM_LISTS.length;

  const show = (): void => {
    entries.value = chosen < 0 ? "" : (lists()[chosen]?.join("\n") ?? "");
    entries.disabled = is_built_in();
    add.disabled = is_built_in();
    remove.disabled = chosen < BUILT_IN_CUSTOM_LISTS.length;
  };
  const draw = (): void => {
    const options = [
      [NEW_LIST, "NEW LIST"] as const,
      ...lists().map((list, index) => [String(index), list.join(", ")] as const),
    ];
    const listbox = code.dialogListbox(
      `${id}-names`,
      "Custom lists:",
      options,
      chosen < 0 ? NEW_LIST : String(chosen),
      (value) => {
        chosen = value === NEW_LIST ? -1 : Number(value);
        show();
      },
    );
    list_slot.replaceChildren(listbox.element);
    show();
  };

  // Add saves the typed entries: as a new list on NEW LIST, else over the selected list.
  const save = (): boolean => {
    // One entry per line, as Excel's note says; blank lines are not entries.
    const typed = entries.value
      .split(/\r?\n/u)
      .map((line) => line.trim())
      .filter((line) => line !== "");
    if (typed.length === 0 || is_built_in()) return false;
    const user_index = chosen - BUILT_IN_CUSTOM_LISTS.length;
    user =
      chosen < 0
        ? [...user, typed]
        : user.map((list, index) => (index === user_index ? typed : list));
    chosen = chosen < 0 ? lists().length - 1 : chosen;
    host.change(user);
    draw();
    return true;
  };
  add.addEventListener("click", save);

  const closers = new Set<() => void>();
  remove.addEventListener("click", () => {
    const inner = nestedDialogHost(host.dialogs, closers, () => remove.focus());
    void code
      .confirmDialog(inner, { title: "Custom Lists", message: DELETE_WARNING })
      .result.then((confirmed) => {
        if (!confirmed) return;
        user = user.filter((_, index) => index !== chosen - BUILT_IN_CUSTOM_LISTS.length);
        chosen = -1;
        host.change(user);
        draw();
      });
  });

  const body = h(
    "div",
    "sheetwrite-custom-lists",
    list_slot,
    h(
      "div",
      "sheetwrite-dialog-field",
      h("label", { className: "sheetwrite-dialog-label", htmlFor: entries.id }, "List entries:"),
      entries,
    ),
    h("div", "sheetwrite-custom-lists-actions", add, remove),
    h("p", "sheetwrite-dialog-note", ENTER_NOTE),
  );
  draw();

  const dialog = code.openDialog(host.dialogs, {
    title: "Custom Lists",
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    accept: () => {
      if (chosen < 0) save();
      return true;
    },
  });
  const answer = await dialog.result;
  for (const close of closers) close();
  return answer === "ok" && chosen >= 0 ? (lists()[chosen] ?? null) : null;
}
