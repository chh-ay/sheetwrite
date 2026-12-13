// What the grid gives a dialog module: its dialog surface with the dialog
// shell (dialog.ts) loaded. Types only, so a dialog module never imports the
// shell itself and every bundler keeps the shell in one chunk of its own.

import type * as dialog_shell from "./dialog.js";
import type { DialogSurface } from "./dialog.js";

/** The dialog shell module: what a dialog module takes from its {@link DialogHost}. */
export type DialogCode = typeof dialog_shell;

/** A surface with the dialog shell loaded: what the grid gives a dialog module. */
export interface DialogHost extends DialogSurface {
  readonly code: DialogCode;
}
