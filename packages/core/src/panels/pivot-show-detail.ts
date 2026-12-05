// Excel's Show Detail dialog: Expand, or a double-click, on an item of the
// innermost row or column field asks which field holds the detail to show.
// The grid loads this as its own chunk, as it loads the other pivot
// dialogs; the PivotTable menu applies the choice.
// https://support.microsoft.com/en-us/excel/expand-collapse-or-show-details-in-a-pivottable-or-pivotchart

import { dialogListbox } from "../dialog-fields.js";
import { openDialog } from "../dialog.js";
import { dialogHostOf } from "../grid-dialogs.js";
import type { Grid } from "../types/grid.js";

/** Excel's dialog title and prompt. */
const SHOW_DETAIL = "Show Detail";
const PROMPT = "Choose the field containing the detail you want to show:";

/** A field the dialog offers: its index and its name. */
export interface ShowDetailField {
  readonly field: number;
  readonly name: string;
}

/**
 * Excel's Show Detail dialog over `fields`, the first selected: the field
 * chosen with OK, or null for Cancel. Null at once when the grid has no
 * dialog host or there is nothing to choose.
 */
export async function chooseShowDetailField(
  grid: Grid,
  fields: readonly ShowDetailField[],
): Promise<number | null> {
  const host = dialogHostOf(grid);
  const first = fields[0];
  if (host === undefined || first === undefined) return null;

  let chosen = first.field;
  const body = document.createElement("div");
  body.className = "sheetwrite-dialog-section";
  const list = dialogListbox(
    "sheetwrite-show-detail",
    PROMPT,
    fields.map(({ field, name }) => [String(field), name] as const),
    String(chosen),
    (value) => {
      chosen = Number(value);
    },
  );
  body.append(list.element);
  const dialog = openDialog(host, {
    title: SHOW_DETAIL,
    size: "small",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: list.list,
  });
  return (await dialog.result) === "ok" ? chosen : null;
}
