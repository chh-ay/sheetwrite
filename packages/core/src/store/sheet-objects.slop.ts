// Really wanted: Workbook::edit with setObject, removeObject and mergeCells; its result names the changed objects.
/**
 * Notes, hyperlinks, merged cells, protected ranges and spill holders. The engine holds them and
 * moves them with their cells. The lists of `Sheet` are copies to draw and check
 * from, see `object-lists.ts`: a change of one object changes its list here too,
 * and an edit that moves cells makes the lists outdated that the engine names.
 */
import type { CellStore } from "@sheetwrite/wasm";

import { cellA1 } from "../a1.js";
import { compareCodeUnits } from "../plain-data.js";
import type { CellHyperlink } from "../types/cell.js";
import type { CellAddress, MergeRange, Range, SheetId } from "../types/coordinates.js";
import type { DocumentOp, ProtectedRange, Sheet, SpillHolderChange } from "../types/document.js";
import type { Problem } from "../types/problem.js";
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
import {
  listOf,
  type ListSource,
  ObjectList,
  showList,
  type ShownTypes,
  withTwins,
} from "./object-lists.js";
import type { SheetRegistry } from "./sheet-registry.js";
import type { SettingsChange, SheetRows } from "./sheet-rows.slop.js";
import {
  type TableChange,
  type TableObject,
  tableRestores,
  tablesAfter,
  tablesById,
} from "./table-objects.js";

/** What the undo of a move needs besides the cells back. */
export interface MovedRestores {
  /** Names and formulas can read them, so they come first. */
  readonly tables: readonly DocumentOp[];
  readonly others: readonly DocumentOp[];
  readonly settings: readonly SettingsChange[];
}

export const NO_RESTORES: MovedRestores = { tables: [], others: [], settings: [] };

type AnyChange = ObjectChange | TableChange | SettingsChange;

const is_of_table = (change: AnyChange): change is TableChange => change.type === "table";
const is_of_settings = (change: AnyChange): change is SettingsChange => change.type === "settings";

type Answer =
  | { readonly refused: { readonly code: string } }
  | {
      readonly changed: readonly {
        readonly type: ObjectType | "table" | "conditionalFormat" | "settings";
        readonly sheetId: SheetId;
        /** Only the places of the objects are new. */
        readonly shifted?: true;
      }[];
      readonly undo: readonly (ObjectChange | TableChange | SettingsChange)[];
      readonly afterMovingBack?: readonly (ObjectChange | TableChange)[];
      readonly problems?: readonly Problem[];
    };

// Really wanted: `Workbook`'s names, so that the grid keeps no list that it has to undo itself.
function slop_without_names(answer: Answer): Answer {
  if ("refused" in answer) return answer;

  const is_kept = ({ type }: { readonly type: string }) => type !== "name";
  const { changed, undo, afterMovingBack: after_back } = answer;
  return {
    ...answer,
    changed: changed.filter(is_kept),
    undo: undo.filter(is_kept),
    ...(after_back && { afterMovingBack: after_back.filter(is_kept) }),
  };
}

/** The engine's order. */
const by_id = (one: { id: string }, other: { id: string }): number =>
  compareCodeUnits(one.id, other.id);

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

/** An object of the engine as a sheet shows it. */
const SHOWN: {
  readonly [Type in ObjectType]: (sheet: SheetId, object: ObjectTypes[Type]) => ShownTypes[Type];
} = {
  note: noteOf,
  merge: (_, merge) => mergeOf(merge),
  link: linkOf,
  protectedRange: protectedRangeOf,
  spillHolder: (_, holder) => spillHolderOf(holder),
};

/** An object at the new place that `sheetObjectAreas` gives for its position. */
const PLACED: {
  readonly [Type in ObjectType]: (
    shown: ShownTypes[Type],
    sheet: SheetId,
    areas: Uint32Array,
    position: number,
  ) => ShownTypes[Type];
} = {
  note: (note, sheet, areas, position) => {
    const { r0: row, c0: col } = area_at(areas, position);

    return { ...note, addr: { sheet, row, col } };
  },
  merge: (_merge, _sheet, areas, position) => area_at(areas, position),
  link: (link, sheet, areas, position) => ({
    ...link,
    ranges: [range_at(sheet, areas, position)],
  }),
  protectedRange: (range, sheet, areas, position) => ({
    ...range,
    ranges: [range_at(sheet, areas, position)],
  }),
  spillHolder: (_holder, sheet, areas, position) => range_at(sheet, areas, position).start,
};

const source_of = <Type extends ObjectType>(
  sheet: SheetId,
  type: Type,
  objects: readonly ObjectTypes[Type][],
): ListSource<ShownTypes[Type]> => ({
  shown: objects.map((object) => SHOWN[type](sheet, object)),
  ids: () => objects.map(({ id }) => id),
});

export class SheetObjects {
  private last_id = 0;

  constructor(
    /** Freeing the engine's memory replaces its store. */
    private readonly wasm: () => CellStore,
    private readonly sheets: SheetRegistry,
    /** Whether the edit that applies is in someone else's document already, or an undo. */
    private readonly by_peer: () => boolean,
    private readonly rows: SheetRows,
    /** The grid still keeps its own conditional formats, and sends them again. */
    private readonly slop_formats_moved: (sheet: SheetId) => void,
  ) {}

  /** The engine takes away merges that meet someone else's table. */
  readMergesAgain(sheet: Sheet): void {
    if (sheet.merges?.length) this.outdate(sheet, "merge", false);
  }

  /** After the engine took the bytes of `before`: the objects have the ids from there. */
  continueAfter(before: SheetObjects): void {
    this.last_id = before.last_id;
    for (const sheet of this.sheets.workbook.sheets) {
      for (const type of Object.keys(SHOWN) as ObjectType[]) this.outdate(sheet, type, false);
    }
  }

  /** Why the engine refused the last change; undefined when it made it. */
  refusal: string | undefined;

  /** Gives the engine the lists of sheets that a snapshot brought; false when it refuses one. */
  load(sheets: readonly Sheet[]): boolean {
    const changes: ObjectChange[] = [];
    const shows: (() => void)[] = [];

    for (const sheet of sheets) {
      const sheet_id = sheet.id;

      // A file can have them, and they show nothing.
      const notes = sheet.notes?.filter(({ text }) => text.length > 0);
      const merges = sheet.merges?.filter(({ r0, c0, r1, c1 }) => r0 !== r1 || c0 !== c1);

      if (merges?.length) {
        const objects = merges.map((merge) => ({ id: this.next_id(), area: mergeArea(merge) }));
        for (const put of objects) changes.push({ type: "merge", sheetId: sheet_id, put });
        shows.push(() => this.show(sheet, "merge", source_of(sheet_id, "merge", objects)));
      }

      if (notes?.length) {
        const objects = notes.map(({ addr, text, visible }) =>
          noteObject(this.next_id(), addr, text, visible === true),
        );
        for (const put of objects) changes.push({ type: "note", sheetId: sheet_id, put });
        shows.push(() => this.show(sheet, "note", source_of(sheet_id, "note", objects)));
      }

      if (sheet.hyperlinks?.length) {
        const links = sheet.hyperlinks.map(linkObject).sort(by_id);
        for (const put of links) changes.push({ type: "link", sheetId: sheet_id, put });
        shows.push(() => this.show(sheet, "link", source_of(sheet_id, "link", links)));
      }

      if (sheet.protectedRanges?.length) {
        const ranges = sheet.protectedRanges.map(protectedRangeObject).sort(by_id);
        for (const put of ranges) changes.push({ type: "protectedRange", sheetId: sheet_id, put });
        const source = source_of(sheet_id, "protectedRange", ranges);
        shows.push(() => this.show(sheet, "protectedRange", source));
      }

      if (sheet.spillHolders?.length) {
        const holders = sheet.spillHolders.map(({ row, col }) => this.new_holder(row, col));
        for (const put of holders) changes.push({ type: "spillHolder", sheetId: sheet_id, put });
        const source = source_of(sheet_id, "spillHolder", holders);
        shows.push(() => this.show(sheet, "spillHolder", source));
      }
    }

    if (changes.length > 0 && this.change(changes) === "refused") return false;

    for (const show of shows) show();

    return true;
  }

  /** Sets the note of a cell, or removes it with an empty text. */
  setNote(addr: CellAddress, text: string, visible: boolean): boolean {
    const cell = cellA1(addr.row, addr.col);
    if (text.length === 0) return this.remove(addr.sheet, "note", cell);

    const known = listOf(this.sheets.sheetMeta(addr.sheet), "note").find(cell);
    const put = noteObject(known?.id ?? this.next_id(), addr, text, visible);

    return this.put(addr.sheet, "note", put);
  }

  addMerge(sheetId: SheetId, merge: MergeRange): boolean {
    return this.put(sheetId, "merge", { id: this.next_id(), area: mergeArea(merge) });
  }

  removeMerge(sheetId: SheetId, merge: MergeRange): boolean {
    return this.remove(sheetId, "merge", mergeArea(merge));
  }

  setHyperlink(sheetId: SheetId, link: CellHyperlink): boolean {
    return this.put(sheetId, "link", linkObject(link));
  }

  removeHyperlink(sheetId: SheetId, id: string): boolean {
    return this.remove(sheetId, "link", id);
  }

  setProtectedRange(sheetId: SheetId, range: ProtectedRange): boolean {
    return this.put(sheetId, "protectedRange", protectedRangeObject(range));
  }

  removeProtectedRange(sheetId: SheetId, id: string): boolean {
    return this.remove(sheetId, "protectedRange", id);
  }

  /** False when nothing changes, because every cell has or lacks its mark already. */
  setSpillHolders(sheetId: SheetId, cells: readonly SpillHolderChange[]): boolean {
    const sheet = this.sheets.sheetMeta(sheetId);
    const list = listOf(sheet, "spillHolder");
    const changes: ObjectChange[] = [];
    const shows: (() => void)[] = [];

    for (const { row, col, holds } of cells) {
      const cell = cellA1(row, col);
      const there = list.find(cell);
      if (holds === (there !== undefined)) continue;

      if (holds) {
        const put = this.new_holder(row, col);
        changes.push({ type: "spillHolder", sheetId, put });
        shows.push(() => list.set(put.id, { row, col }));
      } else {
        for (const { id } of withTwins(there)) {
          changes.push({ type: "spillHolder", sheetId, remove: id });
        }
        shows.push(() => list.delete(cell));
      }
    }

    if (changes.length === 0 || this.change(changes) === "refused") return false;

    for (const show of shows) show();
    showList(sheet, "spillHolder", list);

    return true;
  }

  private put<Type extends ObjectType>(
    sheet_id: SheetId,
    type: Type,
    put: ObjectTypes[Type],
  ): boolean {
    const sheet = this.sheets.sheetMeta(sheet_id);
    const list = listOf(sheet, type);
    list.load();
    const outcome = this.change([{ type, sheetId: sheet_id, put } as ObjectChange]);
    if (outcome === "refused") return false;
    // Someone else's merge on a table is gone at once.
    if (outcome === "same") return true;

    list.set(put.id, SHOWN[type](sheet_id, put));
    showList(sheet, type, list);

    return true;
  }

  /** False when the sheet has no object with this key. */
  private remove(sheet_id: SheetId, type: ObjectType, key: string): boolean {
    const list = listOf(this.sheets.sheetMeta(sheet_id), type);
    const known = list.find(key);
    if (!known) return false;
    const removal = { type, sheetId: sheet_id, remove: known.id } as ObjectChange;
    if (this.change([removal]) === "refused") return false;

    list.delete(key);

    return true;
  }

  private new_holder(row: number, col: number): SpillHolderObject {
    return { id: this.next_id(), cell: cellA1(row, col) };
  }

  private engine_list<Type extends ObjectType>(handle: number, type: Type): ObjectTypes[Type][] {
    const list = this.wasm().sheetObjects(handle, type);

    return list === undefined ? [] : (JSON.parse(list) as ObjectTypes[Type][]);
  }

  /** Why an object refused the last move of cells; undefined when none did. */
  takeRefusal(): string | undefined {
    const answer = this.wasm().takeSideEffects();
    const moved = answer === undefined ? undefined : (JSON.parse(answer) as Answer);

    return moved && "refused" in moved ? moved.refused.code : undefined;
  }

  /**
   * Reads the tables that the last insert, delete, move, cut or sort changed, and marks the
   * other lists as outdated. Returns the operations that its undo needs besides the edit
   * back; null when it changed none, or when the engine refused the edit.
   */
  takeMoved(): MovedRestores | null {
    const answer = this.wasm().takeSideEffects();
    if (answer === undefined) return null;

    const moved = slop_without_names(JSON.parse(answer) as Answer);
    if ("refused" in moved) return null;

    const with_tables: Sheet[] = [];
    for (const { type, sheetId: sheet_id, shifted } of moved.changed) {
      if (type === "conditionalFormat") {
        this.slop_formats_moved(sheet_id);
        continue;
      }

      const sheet = this.sheets.find(sheet_id);
      // An edit can remove the sheet itself.
      if (!sheet) continue;
      if (type === "settings") this.rows.forget(sheet_id);
      else if (type === "table") with_tables.push(sheet);
      else this.outdate(sheet, type, shifted === true);
    }

    // A removed sheet comes back with its own objects.
    const is_shown = ({ type, sheetId }: { type: string; sheetId: SheetId }): boolean =>
      type !== "conditionalFormat" && this.sheets.find(sheetId) !== undefined;
    const here = moved.undo.filter(is_shown);
    const after_back = (moved.afterMovingBack ?? []).filter(
      (change): change is ObjectChange => !is_of_table(change) && is_shown(change),
    );

    return {
      tables: this.follow_tables(with_tables, here.filter(is_of_table)),
      others: [
        ...after_back.flatMap(removeOperation),
        ...here.flatMap((change) =>
          is_of_table(change) || is_of_settings(change) ? [] : putOperation(change),
        ),
      ],
      settings: here.filter(is_of_settings),
    };
  }

  // Really wanted: opening a file answers with its problems.
  slop_take_repaired(): readonly Problem[] | undefined {
    const answer = this.wasm().takeSideEffects();
    if (answer === undefined) return undefined;

    const moved = JSON.parse(answer) as Answer;
    if ("refused" in moved) throw new Error(`A loaded table was refused: ${moved.refused.code}`);
    if (!moved.changed.some(({ type }) => type === "table")) return undefined;

    const { sheets } = this.sheets.workbook;
    const with_tables = sheets.filter(({ tables }) => tables?.length);
    this.follow_tables(with_tables, []);
    return moved.problems ?? [];
  }

  /** Returns the operations that restore what `undo` has of the tables. */
  private follow_tables(sheets: readonly Sheet[], undo: readonly TableChange[]): DocumentOp[] {
    if (sheets.length === 0) return [];

    const all = this.sheets.workbook.sheets;
    const before = tablesById(all);
    for (const sheet of sheets) {
      const list = this.wasm().sheetObjects(this.sheets.handleOf(sheet.id), "table");
      const objects = list === undefined ? [] : (JSON.parse(list) as TableObject[]);
      sheet.tables = tablesAfter(sheet.id, objects, before);
    }

    return tableRestores(undo, before, tablesById(all));
  }

  private change(changes: readonly ObjectChange[]): "refused" | "same" | "changed" {
    const text = this.wasm().changeObjects(JSON.stringify(changes), this.by_peer());
    const answer = JSON.parse(text) as Answer;
    this.refusal = "refused" in answer ? answer.refused.code : undefined;
    if ("refused" in answer) return "refused";

    return answer.changed.length > 0 ? "changed" : "same";
  }

  /** The list is read when something first asks for it, so many edits in a row read it once. */
  private outdate<Type extends ObjectType>(sheet: Sheet, type: Type, is_shifted: boolean): void {
    const before = is_shifted ? listOf(sheet, type).known : undefined;
    showList(sheet, type, new ObjectList(type, () => this.read(sheet, type, before), before));
  }

  private read<Type extends ObjectType>(
    sheet: Sheet,
    type: Type,
    before: ListSource<ShownTypes[Type]> | undefined,
  ): ListSource<ShownTypes[Type]> {
    // Someone can still hold a sheet that was removed, and which has no handle.
    const is_here = this.sheets.find(sheet.id) === sheet;
    const handle = is_here ? this.sheets.handles.get(sheet.id) : undefined;
    if (handle === undefined) return { shown: [], ids: () => [] };

    const areas = before ? this.wasm().sheetObjectAreas(handle, type) : undefined;
    if (before && areas) {
      const place = PLACED[type];

      return {
        shown: before.shown.map((one, position) => place(one, sheet.id, areas, position)),
        ids: before.ids,
      };
    }

    return source_of(sheet.id, type, this.engine_list(handle, type));
  }

  private show<Type extends ObjectType>(
    sheet: Sheet,
    type: Type,
    source: ListSource<ShownTypes[Type]>,
  ): void {
    showList(sheet, type, new ObjectList(type, () => source));
  }

  /** The engine sorts objects by id, so a new one comes after those before it. */
  private next_id(): string {
    this.last_id += 1;

    return this.last_id.toString().padStart(12, "0");
  }
}
