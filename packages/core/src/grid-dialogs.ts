import type { DialogHost } from "./dialog.js";
import type { Grid } from "./types/grid.js";

/** Each grid's dialog host, so chrome built outside the grid (the shell's name box) opens its dialogs. */
const hosts = new WeakMap<Grid, DialogHost>();

/** Each grid's alert, which loads the dialog code on first use. */
const alerts = new WeakMap<Grid, (title: string, message: string) => void>();

export function registerDialogHost(
  grid: Grid,
  host: DialogHost,
  alert: (title: string, message: string) => void,
): void {
  hosts.set(grid, host);
  alerts.set(grid, alert);
}

/** The host that opens `grid`'s dialogs; undefined for a grid that registered none. */
export function dialogHostOf(grid: Grid): DialogHost | undefined {
  return hosts.get(grid);
}

/**
 * Tell the user `message` in `grid`'s alert dialog with OK. Lazy chunks call
 * it instead of importing the dialog code, which then stays in one chunk of
 * its own in every bundler.
 */
export function gridAlert(grid: Grid, title: string, message: string): void {
  alerts.get(grid)?.(title, message);
}
