import type { DialogHost, openDialog } from "./dialog.js";
import type { StyledRegion } from "./region-styles.js";
import type { Grid } from "./types/grid.js";
import type { SheetSlicer } from "./types/slicer.js";
import type { WorkbookTable } from "./types/table.js";

/** Each grid's dialog host, so chrome built outside the grid (the shell's name box) opens its dialogs. */
const hosts = new WeakMap<Grid, DialogHost>();

/** Each grid's alert, which loads the dialog code on first use. */
const alerts = new WeakMap<Grid, (title: string, message: string) => void>();

/**
 * The table commands a grid runs for the ribbon's Table Design tab and
 * Format as Table gallery. The grid loads `table-commands.ts` and draws table
 * styles, so the ribbon's chunk carries neither.
 */
export interface GridTableCommands {
  /** Table Design › Resize Table on `table`. */
  resize(table: WorkbookTable): void;
  /** Table Design › Header Row or Total Row: `table` gains or loses the row. */
  setRow(table: WorkbookTable, part: "header" | "total", on: boolean): void;
  /**
   * What draws a table's cells in the grid's theme: `table-styles.ts`, which
   * loads on first use. Its result is null for no style or a custom one.
   */
  regions(): Promise<(table: WorkbookTable) => StyledRegion | null>;
}

const table_commands = new WeakMap<Grid, GridTableCommands>();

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

/** What a lazy chunk's own dialogs use of the dialog code (`dialog.ts`). */
export interface DialogCode {
  readonly openDialog: typeof openDialog;
}

/** Each grid's load of the dialog code; see {@link dialogCodeOf}. */
const dialog_code = new WeakMap<Grid, () => Promise<DialogCode>>();

export function registerDialogCode(grid: Grid, load: () => Promise<DialogCode>): void {
  dialog_code.set(grid, load);
}

/**
 * How `grid` loads the dialog code, for a lazy chunk that builds a dialog of
 * its own (the conditional-format rule dialogs). The grid's load keeps the
 * code in one chunk of its own in every bundler; a load from the lazy chunk
 * would make bundlers copy it into every dialog's chunk.
 */
export function dialogCodeOf(grid: Grid): (() => Promise<DialogCode>) | undefined {
  return dialog_code.get(grid);
}

export function registerTableCommands(grid: Grid, commands: GridTableCommands): void {
  table_commands.set(grid, commands);
}

/** `grid`'s table commands; undefined for a grid that registered none. */
export function tableCommandsOf(grid: Grid): GridTableCommands | undefined {
  return table_commands.get(grid);
}

/** The selected slicer or timeline of each grid, which the Slicer and Timeline tabs change. */
const selected_slicers = new WeakMap<Grid, () => SheetSlicer | null>();

export function registerSelectedSlicer(grid: Grid, read: () => SheetSlicer | null): void {
  selected_slicers.set(grid, read);
}

/** The slicer or timeline selected on `grid`'s active sheet, or null. */
export function selectedSlicerOf(grid: Grid): SheetSlicer | null {
  return selected_slicers.get(grid)?.() ?? null;
}
