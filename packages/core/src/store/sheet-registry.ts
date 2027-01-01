import { unknownSheetError } from "../errors.js";
import type { SheetId } from "../types/coordinates.js";
import type { Sheet, Workbook } from "../types/document.js";

export interface SheetHandles {
  readonly live: readonly (readonly [SheetId, number])[];
  readonly retired: readonly (readonly [SheetId, number])[];
}

/**
 * The workbook's sheets and their engine handles. The store parts share one
 * registry, so a lookup of a sheet the workbook lacks fails the same way in
 * each of them.
 *
 * The registry indexes the workbook's sheets by ID. Sheets enter and leave
 * the workbook only through {@link insertSheet} and {@link removeSheetAt},
 * which keep the index in step with `workbook.sheets`.
 *
 * A sheet keeps one engine handle for as long as the store lives. A removed
 * sheet's handle is kept aside, and the sheet takes it again when it comes
 * back (an undone removal, or another client's restore), so whatever still
 * holds the handle, such as an undo snapshot in the engine, reads that sheet.
 */
export class SheetRegistry {
  /** Engine handle of each live sheet. */
  readonly handles = new Map<SheetId, number>();
  /** Sheet of each engine handle; a removed sheet's handle has none. */
  readonly idsByHandle: SheetId[] = [];
  private readonly retired = new Map<SheetId, number>();
  private readonly by_id = new Map<SheetId, Sheet>();

  constructor(readonly workbook: Workbook) {
    for (const sheet of workbook.sheets) this.by_id.set(sheet.id, sheet);
  }

  /** Engine handle of `sheet`; an unknown sheet throws `unknownSheetError`. */
  handleOf(sheet: SheetId): number {
    const handle = this.handles.get(sheet);
    if (handle === undefined) throw unknownSheetError(sheet);

    return handle;
  }

  /** Record that the engine holds `sheet` at `handle`. */
  bind(sheet: SheetId, handle: number): void {
    this.handles.set(sheet, handle);
    this.idsByHandle[handle] = sheet;
    this.retired.delete(sheet);
  }

  /** Drop the handle of `sheet`, which the engine removed, and keep it for the sheet's return. */
  retire(sheet: SheetId): void {
    const handle = this.handleOf(sheet);
    this.handles.delete(sheet);
    delete this.idsByHandle[handle];
    this.retired.set(sheet, handle);
  }

  /** The handle `sheet` had when it was removed; undefined for a sheet never removed. */
  retiredHandle(sheet: SheetId): number | undefined {
    return this.retired.get(sheet);
  }

  /** The IDs of the removed sheets that have not come back. */
  retiredIds(): IterableIterator<SheetId> {
    return this.retired.keys();
  }

  /** Where the engine holds each sheet now, removed ones included. */
  copyHandles(): SheetHandles {
    return { live: [...this.handles], retired: [...this.retired] };
  }

  /** For an engine that took the state from which `handles` were copied. */
  takeHandles({ live, retired }: SheetHandles): void {
    this.handles.clear();
    this.idsByHandle.length = 0;
    this.retired.clear();
    for (const [sheet, handle] of live) this.bind(sheet, handle);
    for (const [sheet, handle] of retired) this.retired.set(sheet, handle);
  }

  /** Metadata of `sheet`, or undefined when the workbook has no such sheet. */
  find(sheet: SheetId): Sheet | undefined {
    return this.by_id.get(sheet);
  }

  /** Metadata of `sheet`; an unknown sheet throws `unknownSheetError`. */
  sheetMeta(sheet: SheetId): Sheet {
    const meta = this.by_id.get(sheet);
    if (!meta) throw unknownSheetError(sheet);

    return meta;
  }

  /** Put `sheet` at position `order` of the workbook's sheets. */
  insertSheet(sheet: Sheet, order: number): void {
    this.workbook.sheets.splice(order, 0, sheet);
    this.by_id.set(sheet.id, sheet);
  }

  /** Remove the sheet at position `index` of the workbook's sheets. */
  removeSheetAt(index: number): void {
    const [removed] = this.workbook.sheets.splice(index, 1);
    if (removed) this.by_id.delete(removed.id);
  }
}
