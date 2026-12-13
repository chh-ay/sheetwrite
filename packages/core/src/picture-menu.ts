import type { ContextMenuItem } from "./types/grid.js";
import type { SheetPicture } from "./types/picture.js";

/** What the picture menu's own rows run. */
export interface PictureMenuActions {
  readonly editable: () => boolean;
  readonly arrange: (to: "front" | "back") => void;
  readonly editAltText: () => void;
  readonly remove: () => void;
}

/**
 * The picture's menu, as Excel's: Cut, Copy and Paste, Bring to Front and
 * Send to Back among the sheet's pictures (each disabled where the picture
 * already is), Edit Alt Text…, and Delete Picture. A read-only grid shows
 * only the rows that change nothing; a screen reader reads the alt text
 * from the picture itself.
 */
export function pictureMenuItems(
  picture: SheetPicture,
  order: readonly SheetPicture[],
  actions: PictureMenuActions,
): ContextMenuItem[] {
  const index = order.findIndex((entry) => entry.id === picture.id);
  const { editable } = actions;
  return [
    { action: "cut" },
    { action: "copy" },
    { action: "paste" },
    { action: "separator" },
    {
      id: "bringToFront",
      label: "Bring to Front",
      icon: "bringToFront",
      visible: editable,
      disabled: index === order.length - 1,
      onClick: () => actions.arrange("front"),
    },
    {
      id: "sendToBack",
      label: "Send to Back",
      icon: "sendToBack",
      visible: editable,
      disabled: index === 0,
      onClick: () => actions.arrange("back"),
    },
    { action: "separator" },
    {
      id: "editAltText",
      label: "Edit Alt Text…",
      icon: "altText",
      visible: editable,
      onClick: actions.editAltText,
    },
    { action: "separator" },
    {
      id: "deletePicture",
      label: "Delete Picture",
      icon: "deletePicture",
      visible: editable,
      onClick: actions.remove,
    },
  ];
}
