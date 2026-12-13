import type { DialogCode, DialogHost } from "./dialog-host.js";
import type { DialogSurface } from "./dialog.js";
import type { formatCellsDialog } from "./format-cells.js";
import type { StyledRegion } from "./region-styles.js";
import type { ConditionalFormatRule } from "./types/cell.js";
import type { Grid } from "./types/grid.js";
import type { SheetSlicer } from "./types/slicer.js";
import type { WorkbookTable } from "./types/table.js";

/** Each grid's dialog surface, so chrome built outside the grid (the shell's name box) opens its dialogs. */
const hosts = new WeakMap<Grid, DialogSurface>();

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
  /** Data › Filter in `table` without a header row: the header row comes back with its buttons. */
  filterHeader(table: WorkbookTable): void;
  /**
   * What draws a table's cells in the grid's theme: `table-styles.ts`, which
   * loads on first use. Its result is null for no style or a custom one.
   */
  regions(): Promise<(table: WorkbookTable) => StyledRegion | null>;
}

const table_commands = new WeakMap<Grid, GridTableCommands>();

export function registerDialogHost(
  grid: Grid,
  host: DialogSurface,
  alert: (title: string, message: string) => void,
): void {
  hosts.set(grid, host);
  alerts.set(grid, alert);
}

/** The surface `grid`'s dialogs open on; undefined for a grid that registered none. */
export function dialogHostOf(grid: Grid): DialogSurface | undefined {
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

/** What a lazy chunk's own dialogs use of Format Cells (`format-cells.ts`), for a rule's format. */
interface FormatCellsCode {
  readonly formatCellsDialog: typeof formatCellsDialog;
}

/**
 * How a grid loads the dialog shell and Format Cells, for a lazy chunk that
 * builds dialogs of its own (the conditional-format rule dialogs, the pivot
 * dialogs). The grid's loads keep the code in the chunks the grid's own
 * dialogs use, in every bundler; a load from the lazy chunk would make
 * bundlers copy it into every dialog's chunk.
 */
export interface DialogCodeLoads {
  readonly dialogs: () => Promise<DialogCode>;
  readonly formatCells: () => Promise<FormatCellsCode>;
}

/** Each grid's dialog code loads; see {@link DialogCodeLoads}. */
const dialog_code = new WeakMap<Grid, DialogCodeLoads>();

export function registerDialogCode(grid: Grid, loads: DialogCodeLoads): void {
  dialog_code.set(grid, loads);
}

/** `grid`'s dialog code loads; undefined for a grid that registered none. */
export function dialogCodeOf(grid: Grid): DialogCodeLoads | undefined {
  return dialog_code.get(grid);
}

/**
 * `grid`'s dialog host with the shell loaded, for a lazy chunk's own
 * dialogs; undefined for a grid that registered none.
 */
export async function loadDialogHost(grid: Grid): Promise<DialogHost | undefined> {
  const surface = hosts.get(grid);
  const loads = dialog_code.get(grid);
  if (surface === undefined || loads === undefined) return undefined;
  return { ...surface, code: await loads.dialogs() };
}

/**
 * Paints a conditional-format rule over the sheet without committing it,
 * as Excel previews a rule while its dialog is open; null stops.
 */
export type ConditionalPreview = (rule: ConditionalFormatRule | null) => void;

const conditional_previews = new WeakMap<Grid, ConditionalPreview>();

export function registerConditionalPreview(grid: Grid, preview: ConditionalPreview): void {
  conditional_previews.set(grid, preview);
}

/**
 * `grid`'s rule preview, for the lazy rule dialogs; undefined for a grid
 * that registered none.
 */
export function conditionalPreviewOf(grid: Grid): ConditionalPreview | undefined {
  return conditional_previews.get(grid);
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
