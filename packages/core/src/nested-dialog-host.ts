import type { DialogSurface } from "./dialog.js";

/**
 * A host for a dialog opened from inside another, as Format Cells from a
 * rule dialog or Custom Lists from the Sort dialog: the grid's own host
 * would close the outer dialog when it opens. The inner one is added to
 * `closers`, for the outer one to close as it closes, and gives the focus
 * back to `focus`.
 */
export function nestedDialogHost(
  host: DialogSurface,
  closers: Set<() => void>,
  focus: () => void,
): DialogSurface {
  return {
    host: host.host,
    theme: () => host.theme(),
    icons: () => host.icons(),
    lookOf: (style) => host.lookOf(style),
    returnFocus: focus,
    adopt: (close) => closers.add(close),
  };
}
