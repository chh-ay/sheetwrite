/**
 * Notes, hyperlinks, merged cells and protected ranges. The engine holds them and
 * moves them with their cells. The lists of `Sheet` are copies to draw and check
 * from: a change of one object changes its list here too, and an edit that moves
 * cells makes the lists outdated that the engine names.
 */
import type { CellStore } from "@sheetwrite/wasm";

import { cellA1 } from "../a1.js";
import { compareCodeUnits } from "../plain-data.js";
import type { CellHyperlink } from "../types/cell.js";
import type { CellAddress, MergeRange, SheetId } from "../types/coordinates.js";
import type { DocumentOp, ProtectedRange, Sheet } from "../types/document.js";
import {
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

type Answer =
  | { readonly refused: { readonly code: string } }
  | {
      readonly changed: readonly { readonly type: ObjectType; readonly sheetId: SheetId }[];
      readonly undo: readonly ObjectChange[];
      readonly afterMovingBack?: readonly ObjectChange[];
    };

const LIST_NAMES = {
  note: "notes",
  merge: "merges",
  link: "hyperlinks",
  protectedRange: "protectedRanges",
} as const satisfies Record<ObjectType, keyof Sheet>;

/** The lists that an edit changed, and the operations its undo needs besides the edit back. */
export interface MovedSheetObjects {
  readonly sheetsWithNewBlockers: ReadonlySet<SheetId>;
  readonly restores: readonly DocumentOp[];
}

/** The engine's order, so that a list is the same whether it was changed here or read again. */
const by_id = (one: { id: string }, other: { id: string }): number =>
  compareCodeUnits(one.id, other.id);

/** `list`, which is in the engine's order, with `item` in the place of its id. */
function with_id<T extends { id: string }>(list: readonly T[] = [], item: T): T[] {
  let place = 0;
  let end = list.length;
  while (place < end) {
    const middle = (place + end) >>> 1;
    if (by_id(list[middle]!, item) < 0) place = middle + 1;
    else end = middle;
  }

  const next = list.slice();
  next.splice(place, list[place]?.id === item.id ? 1 : 0, item);

  return next;
}

const without_id = <T extends { id: string }>(list: readonly T[] = [], id: string): T[] =>
  list.filter((item) => item.id !== id);

export class SheetObjects {
  /** By sheet, the id of the note on a cell, such as `B2`, and of the merge of an area. */
  private readonly notes = new Map<SheetId, Map<string, string>>();
  private readonly merges = new Map<SheetId, Map<string, string>>();
  private last_id = 0;

  /** Makes a list of the engine the list of the sheet. */
  private readonly show: {
    readonly [Type in ObjectType]: (sheet: Sheet, objects: readonly ObjectTypes[Type][]) => void;
  } = {
    note: (sheet, notes) => {
      this.notes.set(sheet.id, new Map(notes.map(({ id, cell }) => [cell, id])));
      sheet.notes = notes.map((note) => noteOf(sheet.id, note));
    },
    merge: (sheet, merges) => {
      this.merges.set(sheet.id, new Map(merges.map(({ id, area }) => [area, id])));
      sheet.merges = merges.map(mergeOf);
    },
    link: (sheet, links) => {
      sheet.hyperlinks = links.map((link) => linkOf(sheet.id, link));
    },
    protectedRange: (sheet, ranges) => {
      sheet.protectedRanges = ranges.map((range) => protectedRangeOf(sheet.id, range));
    },
  };

  constructor(
    /** Freeing the engine's memory replaces its store. */
    private readonly wasm: () => CellStore,
    private readonly sheets: SheetRegistry,
  ) {}

  /** Gives the engine the lists of sheets that a snapshot brought; false when it refuses one. */
  load(sheets: readonly Sheet[]): boolean {
    const changes: ObjectChange[] = [];
    const shows: (() => void)[] = [];

    for (const sheet of sheets) {
      const sheet_id = sheet.id;
      this.frozenLinesChanged(sheet);

      if (sheet.notes?.length) {
        const notes = sheet.notes.map(({ addr, text, visible }) =>
          noteObject(this.next_id(), addr, text, visible === true),
        );
        for (const put of notes) changes.push({ type: "note", sheetId: sheet_id, put });
        shows.push(() => this.show.note(sheet, notes));
      }

      if (sheet.merges?.length) {
        const merges = sheet.merges.map((merge) => ({
          id: this.next_id(),
          area: mergeArea(merge),
        }));
        for (const put of merges) changes.push({ type: "merge", sheetId: sheet_id, put });
        shows.push(() => this.show.merge(sheet, merges));
      }

      if (sheet.hyperlinks?.length) {
        const links = sheet.hyperlinks.map(linkObject).sort(by_id);
        for (const put of links) changes.push({ type: "link", sheetId: sheet_id, put });
        shows.push(() => this.show.link(sheet, links));
      }

      if (sheet.protectedRanges?.length) {
        const ranges = sheet.protectedRanges.map(protectedRangeObject).sort(by_id);
        for (const put of ranges) changes.push({ type: "protectedRange", sheetId: sheet_id, put });
        shows.push(() => this.show.protectedRange(sheet, ranges));
      }
    }

    if (changes.length > 0 && !this.change(changes)) return false;

    for (const show of shows) show();

    return true;
  }

  frozenLinesChanged(sheet: Sheet): void {
    const handle = this.sheets.handleOf(sheet.id);
    this.wasm().setFrozenLines(handle, sheet.frozenRows ?? 0, sheet.frozenCols ?? 0);
  }

  /** Sets the note of a cell, or removes it with an empty text. */
  setNote(addr: CellAddress, text: string, visible: boolean): boolean {
    const sheet_id = addr.sheet;
    const sheet = this.with_current(sheet_id, "note");
    const ids = ids_of(this.notes, sheet_id);
    const cell = cellA1(addr.row, addr.col);
    const known_id = ids.get(cell);
    const is_on_cell = (note: { addr: CellAddress }) =>
      note.addr.row === addr.row && note.addr.col === addr.col;

    if (text.length === 0) {
      if (known_id === undefined) return false;
      if (!this.change([{ type: "note", sheetId: sheet_id, remove: known_id }])) return false;

      ids.delete(cell);
      sheet.notes = sheet.notes?.filter((note) => !is_on_cell(note));

      return true;
    }

    const put = noteObject(known_id ?? this.next_id(), addr, text, visible);
    if (!this.change([{ type: "note", sheetId: sheet_id, put }])) return false;

    const note = noteOf(sheet_id, put);
    ids.set(cell, put.id);
    sheet.notes =
      known_id === undefined
        ? [...(sheet.notes ?? []), note]
        : sheet.notes?.map((other) => (is_on_cell(other) ? note : other));

    return true;
  }

  addMerge(sheetId: SheetId, merge: MergeRange): boolean {
    const sheet = this.with_current(sheetId, "merge");
    const put = { id: this.next_id(), area: mergeArea(merge) };
    if (!this.change([{ type: "merge", sheetId, put }])) return false;

    ids_of(this.merges, sheetId).set(put.area, put.id);
    sheet.merges = [...(sheet.merges ?? []), mergeOf(put)];

    return true;
  }

  /** The caller has checked that the sheet has this merge. */
  removeMerge(sheetId: SheetId, merge: MergeRange): boolean {
    const sheet = this.with_current(sheetId, "merge");
    const ids = ids_of(this.merges, sheetId);
    const area = mergeArea(merge);
    const id = ids.get(area);
    if (id === undefined || !this.change([{ type: "merge", sheetId, remove: id }])) return false;

    ids.delete(area);
    // Merges don't overlap, so only one of them starts there.
    sheet.merges = sheet.merges?.filter(({ r0, c0 }) => r0 !== merge.r0 || c0 !== merge.c0);

    return true;
  }

  setHyperlink(sheetId: SheetId, link: CellHyperlink): boolean {
    const sheet = this.with_current(sheetId, "link");
    const put = linkObject(link);
    if (!this.change([{ type: "link", sheetId, put }])) return false;

    sheet.hyperlinks = with_id(sheet.hyperlinks, linkOf(sheetId, put));

    return true;
  }

  removeHyperlink(sheetId: SheetId, id: string): boolean {
    const sheet = this.with_current(sheetId, "link");
    if (!this.change([{ type: "link", sheetId, remove: id }])) return false;

    sheet.hyperlinks = without_id(sheet.hyperlinks, id);

    return true;
  }

  setProtectedRange(sheetId: SheetId, range: ProtectedRange): boolean {
    const sheet = this.with_current(sheetId, "protectedRange");
    const put = protectedRangeObject(range);
    if (!this.change([{ type: "protectedRange", sheetId, put }])) return false;

    sheet.protectedRanges = with_id(sheet.protectedRanges, protectedRangeOf(sheetId, put));

    return true;
  }

  removeProtectedRange(sheetId: SheetId, id: string): boolean {
    const sheet = this.with_current(sheetId, "protectedRange");
    if (!this.change([{ type: "protectedRange", sheetId, remove: id }])) return false;

    sheet.protectedRanges = without_id(sheet.protectedRanges, id);

    return true;
  }

  /**
   * Marks the lists as outdated that the last insert, delete, move, cut or sort changed.
   * Null when it changed none, or when the engine refused the edit.
   */
  takeMoved(): MovedSheetObjects | null {
    const answer = this.wasm().takeMovedObjects();
    if (answer === undefined) return null;

    const moved = JSON.parse(answer) as Answer;
    if ("refused" in moved) return null;

    for (const { type, sheetId: sheet_id } of moved.changed) {
      const sheet = this.sheets.find(sheet_id);
      // An edit can remove the sheet itself.
      if (sheet) this.outdate(sheet, type);
      else this.forget(sheet_id);
    }

    // A removed sheet comes back with its own objects.
    const is_here = (change: ObjectChange) => this.sheets.find(change.sheetId) !== undefined;

    return {
      sheetsWithNewBlockers: new Set(
        moved.changed
          .filter(({ type }) => type === "merge" || type === "protectedRange")
          .map((changed) => changed.sheetId),
      ),
      restores: [
        ...(moved.afterMovingBack ?? []).filter(is_here).flatMap(removeOperation),
        ...moved.undo.filter(is_here).flatMap(putOperation),
      ],
    };
  }

  private change(changes: readonly ObjectChange[]): boolean {
    const answer = JSON.parse(this.wasm().changeObjects(JSON.stringify(changes))) as Answer;

    return !("refused" in answer);
  }

  /** The list is read when something first asks for it, so many edits in a row read it once. */
  private outdate(sheet: Sheet, type: ObjectType): void {
    const name = LIST_NAMES[type];
    const shared = { configurable: true, enumerable: true };

    Object.defineProperty(sheet, name, {
      ...shared,
      get: () => {
        this.read(sheet, type);

        return sheet[name];
      },
      set: (value) => {
        Object.defineProperty(sheet, name, { ...shared, writable: true, value });
      },
    });
  }

  /** The sheet, with a current list. A setter needs it before it changes the engine. */
  private with_current(sheet_id: SheetId, type: ObjectType): Sheet {
    const sheet = this.sheets.sheetMeta(sheet_id);
    void sheet[LIST_NAMES[type]];

    return sheet;
  }

  private read<Type extends ObjectType>(sheet: Sheet, type: Type): void {
    // Someone can still hold a sheet that was removed, and which has no handle.
    const is_here = this.sheets.find(sheet.id) === sheet;
    const handle = is_here ? this.sheets.handles.get(sheet.id) : undefined;
    const list = handle === undefined ? undefined : this.wasm().sheetObjects(handle, type);
    const objects = list === undefined ? [] : (JSON.parse(list) as ObjectTypes[Type][]);

    this.show[type](sheet, objects);
  }

  private forget(sheet: SheetId): void {
    this.notes.delete(sheet);
    this.merges.delete(sheet);
  }

  /** The engine sorts objects by id, so a new one comes after those before it. */
  private next_id(): string {
    this.last_id += 1;

    return this.last_id.toString().padStart(12, "0");
  }
}

function ids_of(all: Map<SheetId, Map<string, string>>, sheet: SheetId): Map<string, string> {
  let ids = all.get(sheet);
  if (!ids) {
    ids = new Map();
    all.set(sheet, ids);
  }

  return ids;
}
