/**
 * Notes, hyperlinks, merged cells, protected ranges and spill holders. The engine holds them and
 * moves them with their cells. The lists of `Sheet` are copies to draw and check
 * from: a change of one object changes its list here too, and an edit that moves
 * cells makes the lists outdated that the engine names.
 */
import type { CellStore } from "@sheetwrite/wasm";

import { cellA1 } from "../a1.js";
import { compareCodeUnits } from "../plain-data.js";
import type { CellHyperlink } from "../types/cell.js";
import type { CellAddress, MergeRange, Range, SheetId } from "../types/coordinates.js";
import type {
  CellNote,
  DocumentOp,
  ProtectedRange,
  Sheet,
  SpillHolderChange,
} from "../types/document.js";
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
  type SpillHolderObject,
  spillHolderOf,
} from "./object-changes.js";
import type { SheetRegistry } from "./sheet-registry.js";

type Answer =
  | { readonly refused: { readonly code: string } }
  | {
      readonly changed: readonly {
        readonly type: ObjectType;
        readonly sheetId: SheetId;
        /** Only the places of the objects are new. */
        readonly shifted?: true;
      }[];
      readonly undo: readonly ObjectChange[];
      readonly afterMovingBack?: readonly ObjectChange[];
    };

const LIST_NAMES = {
  note: "notes",
  merge: "merges",
  link: "hyperlinks",
  protectedRange: "protectedRanges",
  spillHolder: "spillHolders",
} as const satisfies Record<ObjectType, keyof Sheet>;

/** The lists of a `Sheet` that the engine holds. */
export const OBJECT_LISTS: readonly (keyof Sheet)[] = Object.values(LIST_NAMES);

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

/** The ids of a list of notes or merges, which the list doesn't show. */
class KnownIds {
  private by_place: Map<string, string> | undefined;
  private known: string[] | undefined;

  /** `ids` gives them in the order of the list, and is called at most once. */
  constructor(private readonly read: () => string[] = () => []) {}

  private get ids(): string[] {
    this.known ??= this.read();

    return this.known;
  }

  /** By place, such as `B2`. `places` are those of the list, in its order. */
  at(places: () => string[]): ReadonlyMap<string, string> {
    this.by_place ??= new Map(places().map((place, position) => [place, this.ids[position]!]));

    return this.by_place;
  }

  add(place: string, id: string): void {
    this.ids.push(id);
    this.by_place?.set(place, id);
  }

  remove(place: string, position: number): void {
    this.ids.splice(position, 1);
    this.by_place?.delete(place);
  }

  /** The objects are the same ones at other places. */
  moved(): void {
    this.by_place = undefined;
  }
}

const note_places = (notes: readonly CellNote[] = []) =>
  notes.map(({ addr }) => cellA1(addr.row, addr.col));

const merge_places = (merges: readonly MergeRange[] = []) => merges.map(mergeArea);

/** The area at a position of the numbers that `sheetObjectAreas` gives. */
function area_at(areas: Uint32Array, position: number): MergeRange {
  const start = position * 4;

  return {
    r0: areas[start]!,
    c0: areas[start + 1]!,
    r1: areas[start + 2]!,
    c1: areas[start + 3]!,
  };
}

function range_at(sheet: SheetId, areas: Uint32Array, position: number): Range {
  const { r0, c0, r1, c1 } = area_at(areas, position);

  return { sheet, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

export class SheetObjects {
  private readonly notes = new Map<SheetId, KnownIds>();
  private readonly merges = new Map<SheetId, KnownIds>();
  /**
   * Of each outdated list, how it was before its objects shifted; null when more
   * than their places is new.
   */
  private readonly outdated = new WeakMap<Sheet, Partial<Record<ObjectType, unknown[] | null>>>();
  private last_id = 0;

  /** Makes a list of the engine the list of the sheet. */
  private readonly show: {
    readonly [Type in ObjectType]: (sheet: Sheet, objects: readonly ObjectTypes[Type][]) => void;
  } = {
    note: (sheet, notes) => {
      this.notes.set(sheet.id, new KnownIds(() => notes.map(({ id }) => id)));
      sheet.notes = notes.map((note) => noteOf(sheet.id, note));
    },
    merge: (sheet, merges) => {
      this.merges.set(sheet.id, new KnownIds(() => merges.map(({ id }) => id)));
      sheet.merges = merges.map(mergeOf);
    },
    link: (sheet, links) => {
      sheet.hyperlinks = links.map((link) => linkOf(sheet.id, link));
    },
    protectedRange: (sheet, ranges) => {
      sheet.protectedRanges = ranges.map((range) => protectedRangeOf(sheet.id, range));
    },
    spillHolder: (sheet, holders) => {
      sheet.spillHolders = holders.map(spillHolderOf);
    },
  };

  /** Gives the objects of the list new places. */
  private readonly place: {
    readonly [Type in ObjectType]: (
      sheet: Sheet,
      list: NonNullable<Sheet[(typeof LIST_NAMES)[Type]]>,
      areas: Uint32Array,
    ) => void;
  } = {
    note: (sheet, notes, areas) => {
      this.notes.get(sheet.id)?.moved();
      sheet.notes = notes.map((note, position) => {
        const { r0: row, c0: col } = area_at(areas, position);

        return { ...note, addr: { sheet: sheet.id, row, col } };
      });
    },
    merge: (sheet, merges, areas) => {
      this.merges.get(sheet.id)?.moved();
      sheet.merges = merges.map((_, position) => area_at(areas, position));
    },
    link: (sheet, links, areas) => {
      sheet.hyperlinks = links.map((link, position) => ({
        ...link,
        ranges: [range_at(sheet.id, areas, position)],
      }));
    },
    protectedRange: (sheet, ranges, areas) => {
      sheet.protectedRanges = ranges.map((range, position) => ({
        ...range,
        ranges: [range_at(sheet.id, areas, position)],
      }));
    },
    spillHolder: (sheet, holders, areas) => {
      sheet.spillHolders = holders.map((_, position) => range_at(sheet.id, areas, position).start);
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

      // A file can have them, and they show nothing.
      const notes = sheet.notes?.filter(({ text }) => text.length > 0);
      const merges = sheet.merges?.filter(({ r0, c0, r1, c1 }) => r0 !== r1 || c0 !== c1);
      if (notes && !this.open_notes(sheet, notes)) return false;
      if (merges && !this.open_merges(sheet, merges)) return false;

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

      if (sheet.spillHolders?.length) {
        const holders = sheet.spillHolders.map(({ row, col }) => this.new_holder(row, col));
        for (const put of holders) changes.push({ type: "spillHolder", sheetId: sheet_id, put });
        shows.push(() => this.show.spillHolder(sheet, holders));
      }
    }

    if (changes.length > 0 && !this.change(changes)) return false;

    for (const show of shows) show();

    return true;
  }

  private open_notes(sheet: Sheet, notes: readonly CellNote[]): boolean {
    const cells = new Uint32Array(notes.length * 2);
    const shown: number[] = [];
    notes.forEach(({ addr, visible }, position) => {
      cells[position * 2] = addr.row;
      cells[position * 2 + 1] = addr.col;
      if (visible) shown.push(position);
    });

    const texts = JSON.stringify(notes.map(({ text }) => text.toWellFormed()));
    const handle = this.sheets.handleOf(sheet.id);
    const first_id = this.take_ids(notes.length);
    if (!this.wasm().openNotes(handle, first_id, cells, texts, Uint32Array.from(shown))) {
      return false;
    }

    this.notes.set(sheet.id, new KnownIds(() => counted_ids(first_id, notes.length)));
    sheet.notes = notes.map(({ addr: { row, col }, text, visible }) => ({
      addr: { sheet: sheet.id, row, col },
      text,
      ...(visible ? { visible: true } : {}),
    }));

    return true;
  }

  private open_merges(sheet: Sheet, merges: readonly MergeRange[]): boolean {
    const areas = new Uint32Array(merges.length * 4);
    merges.forEach(({ r0, c0, r1, c1 }, position) => areas.set([r0, c0, r1, c1], position * 4));

    const first_id = this.take_ids(merges.length);
    if (!this.wasm().openMerges(this.sheets.handleOf(sheet.id), first_id, areas)) return false;

    this.merges.set(sheet.id, new KnownIds(() => counted_ids(first_id, merges.length)));
    sheet.merges = merges.map(({ r0, c0, r1, c1 }) => ({ r0, c0, r1, c1 }));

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
    const known = known_ids(this.notes, sheet_id);
    const cell = cellA1(addr.row, addr.col);
    const known_id = known.at(() => note_places(sheet.notes)).get(cell);
    const is_on_cell = (note: { addr: CellAddress }) =>
      note.addr.row === addr.row && note.addr.col === addr.col;

    if (text.length === 0) {
      if (known_id === undefined) return false;
      if (!this.change([{ type: "note", sheetId: sheet_id, remove: known_id }])) return false;

      known.remove(cell, sheet.notes?.findIndex(is_on_cell) ?? 0);
      sheet.notes = sheet.notes?.filter((note) => !is_on_cell(note));

      return true;
    }

    const put = noteObject(known_id ?? this.next_id(), addr, text, visible);
    if (!this.change([{ type: "note", sheetId: sheet_id, put }])) return false;

    const note = noteOf(sheet_id, put);
    if (known_id === undefined) {
      known.add(cell, put.id);
      sheet.notes = [...(sheet.notes ?? []), note];
    } else {
      sheet.notes = sheet.notes?.map((other) => (is_on_cell(other) ? note : other));
    }

    return true;
  }

  addMerge(sheetId: SheetId, merge: MergeRange): boolean {
    const sheet = this.with_current(sheetId, "merge");
    const put = { id: this.next_id(), area: mergeArea(merge) };
    if (!this.change([{ type: "merge", sheetId, put }])) return false;

    known_ids(this.merges, sheetId).add(put.area, put.id);
    sheet.merges = [...(sheet.merges ?? []), mergeOf(put)];

    return true;
  }

  /** The caller has checked that the sheet has this merge. */
  removeMerge(sheetId: SheetId, merge: MergeRange): boolean {
    const sheet = this.with_current(sheetId, "merge");
    const known = known_ids(this.merges, sheetId);
    const area = mergeArea(merge);
    const id = known.at(() => merge_places(sheet.merges)).get(area);
    if (id === undefined || !this.change([{ type: "merge", sheetId, remove: id }])) return false;

    // Merges don't overlap, so only one of them starts there.
    const is_it = ({ r0, c0 }: MergeRange) => r0 === merge.r0 && c0 === merge.c0;
    known.remove(area, sheet.merges?.findIndex(is_it) ?? 0);
    sheet.merges = sheet.merges?.filter((other) => !is_it(other));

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

  /** False when nothing changes, because every cell has or lacks its mark already. */
  setSpillHolders(sheetId: SheetId, cells: readonly SpillHolderChange[]): boolean {
    const sheet = this.sheets.sheetMeta(sheetId);
    const ids = new Map<string, string[]>();
    for (const { id, cell } of this.engine_list(this.sheets.handleOf(sheetId), "spillHolder")) {
      ids.set(cell, [...(ids.get(cell) ?? []), id]);
    }
    const changes = cells.flatMap(({ row, col, holds }): ObjectChange[] => {
      const there = ids.get(cellA1(row, col)) ?? [];
      if (!holds) return there.map((remove) => ({ type: "spillHolder", sheetId, remove }));
      if (there.length > 0) return [];

      return [{ type: "spillHolder", sheetId, put: this.new_holder(row, col) }];
    });
    // Two people can send the same mark.
    if (changes.length === 0) return true;
    if (!this.change(changes)) return false;

    this.outdate(sheet, "spillHolder", false);

    return true;
  }

  private new_holder(row: number, col: number): SpillHolderObject {
    return { id: this.next_id(), cell: cellA1(row, col) };
  }

  private engine_list<Type extends ObjectType>(handle: number, type: Type): ObjectTypes[Type][] {
    const list = this.wasm().sheetObjects(handle, type);

    return list === undefined ? [] : (JSON.parse(list) as ObjectTypes[Type][]);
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

    for (const { type, sheetId: sheet_id, shifted } of moved.changed) {
      const sheet = this.sheets.find(sheet_id);
      // An edit can remove the sheet itself.
      if (sheet) this.outdate(sheet, type, shifted === true);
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
  private outdate(sheet: Sheet, type: ObjectType, is_shifted: boolean): void {
    const name = LIST_NAMES[type];
    const outdated = this.outdated.get(sheet) ?? {};
    const is_outdated = outdated[type] !== undefined;
    const before = is_outdated ? outdated[type] : sheet[name];

    outdated[type] = (is_shifted && before) || null;
    if (is_outdated) return;

    this.outdated.set(sheet, outdated);
    const shared = { configurable: true, enumerable: true };
    Object.defineProperty(sheet, name, {
      ...shared,
      get: () => {
        this.read(sheet, type);

        return sheet[name];
      },
      set: (value) => {
        delete outdated[type];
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
    if (handle === undefined) return this.show[type](sheet, []);

    const before = this.outdated.get(sheet)?.[type] as
      | NonNullable<Sheet[(typeof LIST_NAMES)[Type]]>
      | null
      | undefined;
    const areas = before ? this.wasm().sheetObjectAreas(handle, type) : undefined;
    if (before && areas) return this.place[type](sheet, before, areas);

    this.show[type](sheet, this.engine_list(handle, type));
  }

  private forget(sheet: SheetId): void {
    this.notes.delete(sheet);
    this.merges.delete(sheet);
  }

  private next_id(): string {
    return id_text(this.take_ids(1));
  }

  /** The first of `count` new numbers. */
  private take_ids(count: number): number {
    const first = this.last_id + 1;
    this.last_id += count;

    return first;
  }
}

/** The engine sorts objects by id, so a new one comes after those before it. It counts the same way. */
const id_text = (number: number): string => number.toString().padStart(12, "0");

const counted_ids = (first: number, count: number): string[] =>
  Array.from({ length: count }, (_, position) => id_text(first + position));

function known_ids(all: Map<SheetId, KnownIds>, sheet: SheetId): KnownIds {
  let known = all.get(sheet);
  if (!known) {
    known = new KnownIds();
    all.set(sheet, known);
  }

  return known;
}
