// Excel's Alt Text for a picture: the description a screen reader reads,
// or "Mark as decorative" for a picture that only decorates, which a screen
// reader names and then passes over. Loads with its dialog, the first time
// Edit Alt Text… runs.

import type { DialogHost } from "./dialog-host.js";
import { h } from "./dom.js";
import { MAX_ALT_TEXT } from "./picture.js";
import type { SheetPicture } from "./types/picture.js";

/** The alt text the user chose; null when they cancelled. */
export interface PictureAltText {
  readonly altText: string;
  readonly decorative: boolean;
}

/**
 * Open Alt Text for `picture`. OK resolves with the description, trimmed,
 * and whether the picture is decorative; Cancel and Esc resolve null. A
 * decorative picture keeps no description, as in Excel, so its text box is
 * disabled while the box is checked.
 */
export async function altTextDialog(
  host: DialogHost,
  picture: SheetPicture,
): Promise<PictureAltText | null> {
  const { code } = host;
  const decorative = picture.decorative === true;
  const text = code.dialogTextBox(picture.altText ?? "", MAX_ALT_TEXT, true);
  text.id = `sheetwrite-alt-text-${picture.id}`;
  text.setAttribute("rows", "4");
  text.disabled = decorative;
  const note = h(
    "p",
    { id: `${text.id}-note`, class: "sheetwrite-dialog-note" },
    "How would you describe this picture and its context to someone who is blind or has low vision?",
  );
  text.setAttribute("aria-describedby", note.id);
  const { wrapper, input: decorative_box } = code.dialogCheckbox("Mark as decorative", decorative);
  decorative_box.addEventListener("change", () => {
    text.disabled = decorative_box.checked;
  });

  const body = h(
    "div",
    "sheetwrite-dialog-section",
    h(
      "div",
      "sheetwrite-dialog-field",
      h("label", { class: "sheetwrite-dialog-label", htmlFor: text.id }, "Description"),
      text,
    ),
    note,
    wrapper,
  );
  const dialog = code.openDialog(host, {
    title: "Alt Text",
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: decorative ? decorative_box : text,
  });
  if ((await dialog.result) !== "ok") return null;
  return decorative_box.checked
    ? { altText: "", decorative: true }
    : { altText: text.value.trim(), decorative: false };
}
