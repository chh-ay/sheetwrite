/**
 * Notes, hyperlinks, merged cells and protected ranges. The engine holds them and
 * moves them with their cells. The lists of `Sheet` are copies to draw and check
 * from, read again when the engine reports a change.
 */
import type { CellStore } from "@sheetwrite/wasm";

import type { CellHyperlink } from "../types/cell.js";
import type { CellAddress, MergeRange, SheetId } from "../types/coordinates.js";
import type { DocumentOp, ProtectedRange, Sheet } from "../types/document.js";
import {
  type CellPosition,
  cellPosition,
  linkObject,
  linkOf,
  mergeArea,
  mergeOf,
  noteObject,
  noteOf,
  type ObjectChange,
  type ObjectType,
  type ObjectTypes,
  protectedRangeObject,
  protectedRangeOf,
  putOperation,
  removeOperation,
} from "./object-changes.js";
import type { SheetRegistry } from "./sheet-registry.js";

interface Refusal {
  readonly code: string;
}

type Answer =
  | { readonly refused: Refusal }
  | {
      readonly changed: readonly { readonly type: ObjectType; readonly sheetId: SheetId }[];
      readonly undo: readonly ObjectChange[];
      readonly afterMovingBack?: readonly ObjectChange[];
    };

/** The lists that an edit changed, and the operations its undo needs besides the edit back. */
export interface MovedSheetObjects {
  readonly sheetsWithNewBlockers: ReadonlySet<SheetId>;
  readonly restores: readonly DocumentOp[];
}

const cell_key = ({ rowIndex, columnIndex }: CellPosition): string => `${rowIndex},${columnIndex}`;

export class SheetObjects {
  /** By sheet, the id of the note on a cell and of the merge that starts there. */
  private readonly notes = new Map<SheetId, Map<string, string>>();
  private readonly merges = new Map<SheetId, Map<string, string>>();
  private last_id = 0;

  constructor(
    /** Freeing the engine's memory replaces its store. */
    private readonly wasm: () => CellStore,
    private readonly sheets: SheetRegistry,
  ) {}

  /** Gives the engine the lists of sheets that a snapshot brought; false when it refuses one. */
  load(sheets: readonly Sheet[]): boolean {
    const changes = sheets.flatMap((sheet): ObjectChange[] => {
      const sheetId = sheet.id;

      return [
        ...(sheet.notes ?? []).map(({ addr, text, visible }) => ({
          type: "note" as const,
          sheetId,
          put: noteObject(this.next_id(), addr, text, visible === true),
        })),
        ...(sheet.merges ?? []).map((merge) => ({
          type: "merge" as const,
          sheetId,
          put: { id: this.next_id(), area: mergeArea(merge) },
        })),
        ...(sheet.hyperlinks ?? []).map((link) => ({
          type: "link" as const,
          sheetId,
          put: linkObject(link),
        })),
        ...(sheet.protectedRanges ?? []).map((range) => ({
          type: "protectedRange" as const,
          sheetId,
          put: protectedRangeObject(range),
        })),
      ];
    });

    for (const sheet of sheets) this.frozenLinesChanged(sheet);

    return changes.length === 0 || this.change(changes);
  }

  frozenLinesChanged(sheet: Sheet): void {
    const handle = this.sheets.handleOf(sheet.id);
    this.wasm().setFrozenLines(handle, sheet.frozenRows ?? 0, sheet.frozenCols ?? 0);
  }

  /** Sets the note of a cell, or removes it with an empty text. */
  setNote(addr: CellAddress, text: string, visible: boolean): boolean {
    const id = this.notes.get(addr.sheet)?.get(cell_key(cellPosition(addr)));
    if (text.length === 0) {
      return id !== undefined && this.change([{ type: "note", sheetId: addr.sheet, remove: id }]);
    }

    const put = noteObject(id ?? this.next_id(), addr, text, visible);

    return this.change([{ type: "note", sheetId: addr.sheet, put }]);
  }

  addMerge(sheet: SheetId, merge: MergeRange): boolean {
    const put = { id: this.next_id(), area: mergeArea(merge) };

    return this.change([{ type: "merge", sheetId: sheet, put }]);
  }

  /** The caller has checked that the sheet has this merge. */
  removeMerge(sheet: SheetId, merge: MergeRange): boolean {
    const id = this.merges.get(sheet)?.get(cell_key(mergeArea(merge).first));

    return id !== undefined && this.change([{ type: "merge", sheetId: sheet, remove: id }]);
  }

  setHyperlink(sheet: SheetId, link: CellHyperlink): boolean {
    return this.change([{ type: "link", sheetId: sheet, put: linkObject(link) }]);
  }

  removeHyperlink(sheet: SheetId, id: string): boolean {
    return this.change([{ type: "link", sheetId: sheet, remove: id }]);
  }

  setProtectedRange(sheet: SheetId, range: ProtectedRange): boolean {
    const put = protectedRangeObject(range);

    return this.change([{ type: "protectedRange", sheetId: sheet, put }]);
  }

  removeProtectedRange(sheet: SheetId, id: string): boolean {
    return this.change([{ type: "protectedRange", sheetId: sheet, remove: id }]);
  }

  /**
   * Reads the lists again that the last insert, delete, move, cut or sort changed.
   * Null when it changed none, or when the engine refused the edit.
   */
  takeMoved(): MovedSheetObjects | null {
    const answer = this.wasm().takeMovedObjects();
    if (answer === undefined) return null;

    const moved = JSON.parse(answer) as Answer;
    if ("refused" in moved) return null;

    this.read_changed(moved.changed);

    // A removed sheet comes back with its own objects.
    const is_here = ({ sheetId }: ObjectChange) => this.sheets.find(sheetId) !== undefined;

    return {
      sheetsWithNewBlockers: new Set(
        moved.changed
          .filter(({ type }) => type === "merge" || type === "protectedRange")
          .map(({ sheetId }) => sheetId),
      ),
      restores: [
        ...(moved.afterMovingBack ?? []).filter(is_here).flatMap(removeOperation),
        ...moved.undo.filter(is_here).flatMap(putOperation),
      ],
    };
  }

  private change(changes: readonly ObjectChange[]): boolean {
    const answer = JSON.parse(this.wasm().changeObjects(JSON.stringify(changes))) as Answer;
    if ("refused" in answer) return false;

    this.read_changed(answer.changed);

    return true;
  }

  private read_changed(changed: Extract<Answer, { changed: unknown }>["changed"]): void {
    for (const { type, sheetId } of changed) {
      const sheet = this.sheets.find(sheetId);
      // An edit can remove the sheet itself.
      if (!sheet) continue;

      switch (type) {
        case "note": {
          const notes = this.read(sheetId, type);
          this.notes.set(sheetId, new Map(notes.map(({ id, cell }) => [cell_key(cell), id])));
          sheet.notes = notes.map((note) => noteOf(sheetId, note));
          break;
        }

        case "merge": {
          const merges = this.read(sheetId, type);
          this.merges.set(
            sheetId,
            new Map(merges.map(({ id, area }) => [cell_key(area.first), id])),
          );
          sheet.merges = merges.map(mergeOf);
          break;
        }

        case "link":
          sheet.hyperlinks = this.read(sheetId, type).map((link) => linkOf(sheetId, link));
          break;

        case "protectedRange":
          sheet.protectedRanges = this.read(sheetId, type).map((range) =>
            protectedRangeOf(sheetId, range),
          );
          break;
      }
    }
  }

  private read<Type extends ObjectType>(sheet: SheetId, type: Type): readonly ObjectTypes[Type][] {
    const list = this.wasm().sheetObjects(this.sheets.handleOf(sheet), type);

    return list === undefined ? [] : (JSON.parse(list) as ObjectTypes[Type][]);
  }

  /** The engine sorts objects by id, so a new one comes after those before it. */
  private next_id(): string {
    this.last_id += 1;

    return this.last_id.toString().padStart(12, "0");
  }
}
