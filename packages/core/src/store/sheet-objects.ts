/**
 * Notes, hyperlinks, merged cells and protected ranges. The engine holds them and
 * moves them with their cells. The lists of `Sheet` are copies to draw and check
 * from, read again when the engine reports a change.
 *
 * Operations name a note or a merge by its cells, the engine by an id. Those ids
 * stay in here and in the engine.
 */
import type { CellStore } from "@sheetwrite/wasm";

import type { CellHyperlink, HyperlinkTarget } from "../types/cell.js";
import type { CellAddress, MergeRange, Range, SheetId } from "../types/coordinates.js";
import type { CellNote, DocumentOp, ProtectedRange, Sheet } from "../types/document.js";
import { normalizedRange } from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";

interface CellPosition {
  readonly rowIndex: number;
  readonly columnIndex: number;
}

interface Area {
  readonly first: CellPosition;
  readonly last: CellPosition;
}

interface NoteObject {
  readonly id: string;
  readonly cell: CellPosition;
  readonly text: string;
  readonly shown?: boolean;
}

interface MergeObject {
  readonly id: string;
  readonly area: Area;
}

interface LinkObject {
  readonly id: string;
  readonly areas: readonly Area[];
  readonly target:
    | { readonly web: string }
    | { readonly cells: Area & { readonly sheetId: SheetId } }
    | { readonly broken: true };
  readonly label?: string;
}

interface ProtectedRangeObject {
  readonly id: string;
  readonly areas: readonly Area[];
  readonly label?: string;
  readonly permission?: string;
}

interface ObjectTypes {
  note: NoteObject;
  merge: MergeObject;
  link: LinkObject;
  protectedRange: ProtectedRangeObject;
}

type ObjectType = keyof ObjectTypes;

type ObjectChange = {
  [Type in ObjectType]: { readonly type: Type; readonly sheetId: SheetId } & (
    | { readonly put: ObjectTypes[Type] }
    | { readonly remove: string }
  );
}[ObjectType];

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

const position = (cell: { row: number; col: number }): CellPosition => ({
  rowIndex: cell.row,
  columnIndex: cell.col,
});

function area_of(range: Range): Area {
  const { start, end } = normalizedRange(range);

  return { first: position(start), last: position(end) };
}

const range_of = (sheet: SheetId, { first, last }: Area): Range => ({
  sheet,
  start: { row: first.rowIndex, col: first.columnIndex },
  end: { row: last.rowIndex, col: last.columnIndex },
});

const merge_area = (merge: MergeRange): Area => ({
  first: { rowIndex: merge.r0, columnIndex: merge.c0 },
  last: { rowIndex: merge.r1, columnIndex: merge.c1 },
});

const merge_of = ({ area: { first, last } }: MergeObject): MergeRange => ({
  r0: first.rowIndex,
  c0: first.columnIndex,
  r1: last.rowIndex,
  c1: last.columnIndex,
});

const note_of = (sheet: SheetId, note: NoteObject): CellNote => ({
  addr: { sheet, row: note.cell.rowIndex, col: note.cell.columnIndex },
  text: note.text,
  ...(note.shown ? { visible: true } : {}),
});

function link_target(target: LinkObject["target"]): HyperlinkTarget {
  if ("web" in target) return { kind: "external", url: target.web };
  if ("cells" in target) {
    return { kind: "internal", range: range_of(target.cells.sheetId, target.cells) };
  }

  return { kind: "broken" };
}

const link_of = (sheet: SheetId, link: LinkObject): CellHyperlink => ({
  id: link.id,
  ranges: link.areas.map((area) => range_of(sheet, area)),
  target: link_target(link.target),
  ...(link.label === undefined ? {} : { display: link.label }),
});

const protected_range_of = (sheet: SheetId, object: ProtectedRangeObject): ProtectedRange => ({
  id: object.id,
  ranges: object.areas.map((area) => range_of(sheet, area)),
  ...(object.label === undefined ? {} : { label: object.label }),
  ...(object.permission === undefined ? {} : { permissionKey: object.permission }),
});

function link_object({ id, ranges, target, display }: CellHyperlink): LinkObject {
  const stored: LinkObject["target"] =
    target.kind === "external"
      ? { web: target.url }
      : target.kind === "internal"
        ? { cells: { sheetId: target.range.sheet, ...area_of(target.range) } }
        : { broken: true };

  return {
    id,
    areas: ranges.map(area_of),
    target: stored,
    ...(display === undefined ? {} : { label: display }),
  };
}

const protected_range_object = (range: ProtectedRange): ProtectedRangeObject => ({
  id: range.id,
  areas: range.ranges.map(area_of),
  // The document has no empty texts: none and an empty one mean the same.
  ...(range.label ? { label: range.label } : {}),
  ...(range.permissionKey ? { permission: range.permissionKey } : {}),
});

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
          put: this.new_note(addr, text, visible === true),
        })),
        ...(sheet.merges ?? []).map((merge) => ({
          type: "merge" as const,
          sheetId,
          put: { id: this.next_id(), area: merge_area(merge) },
        })),
        ...(sheet.hyperlinks ?? []).map((link) => ({
          type: "link" as const,
          sheetId,
          put: link_object(link),
        })),
        ...(sheet.protectedRanges ?? []).map((range) => ({
          type: "protectedRange" as const,
          sheetId,
          put: protected_range_object(range),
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
    const id = this.notes.get(addr.sheet)?.get(cell_key(position(addr)));
    if (text.length === 0) {
      return id !== undefined && this.change([{ type: "note", sheetId: addr.sheet, remove: id }]);
    }

    const note = this.new_note(addr, text, visible);
    const put = id === undefined ? note : { ...note, id };

    return this.change([{ type: "note", sheetId: addr.sheet, put }]);
  }

  addMerge(sheet: SheetId, merge: MergeRange): boolean {
    const put = { id: this.next_id(), area: merge_area(merge) };

    return this.change([{ type: "merge", sheetId: sheet, put }]);
  }

  /** The caller has checked that the sheet has this merge. */
  removeMerge(sheet: SheetId, merge: MergeRange): boolean {
    const id = this.merges.get(sheet)?.get(cell_key(merge_area(merge).first));

    return id !== undefined && this.change([{ type: "merge", sheetId: sheet, remove: id }]);
  }

  setHyperlink(sheet: SheetId, link: CellHyperlink): boolean {
    return this.change([{ type: "link", sheetId: sheet, put: link_object(link) }]);
  }

  removeHyperlink(sheet: SheetId, id: string): boolean {
    return this.change([{ type: "link", sheetId: sheet, remove: id }]);
  }

  setProtectedRange(sheet: SheetId, range: ProtectedRange): boolean {
    const put = protected_range_object(range);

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
        ...(moved.afterMovingBack ?? []).filter(is_here).flatMap(remove_operation),
        ...moved.undo.filter(is_here).flatMap(put_operation),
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
          sheet.notes = notes.map((note) => note_of(sheetId, note));
          break;
        }

        case "merge": {
          const merges = this.read(sheetId, type);
          this.merges.set(
            sheetId,
            new Map(merges.map(({ id, area }) => [cell_key(area.first), id])),
          );
          sheet.merges = merges.map(merge_of);
          break;
        }

        case "link":
          sheet.hyperlinks = this.read(sheetId, type).map((link) => link_of(sheetId, link));
          break;

        case "protectedRange":
          sheet.protectedRanges = this.read(sheetId, type).map((range) =>
            protected_range_of(sheetId, range),
          );
          break;
      }
    }
  }

  private read<Type extends ObjectType>(sheet: SheetId, type: Type): readonly ObjectTypes[Type][] {
    const list = this.wasm().sheetObjects(this.sheets.handleOf(sheet), type);

    return list === undefined ? [] : (JSON.parse(list) as ObjectTypes[Type][]);
  }

  private new_note(addr: CellAddress, text: string, shown: boolean): NoteObject {
    return { id: this.next_id(), cell: position(addr), text, ...(shown ? { shown } : {}) };
  }

  /** The engine sorts objects by id, so a new one comes after those before it. */
  private next_id(): string {
    this.last_id += 1;

    return this.last_id.toString().padStart(12, "0");
  }
}

/** What takes away an object as moving its cells back leaves it. */
function remove_operation(change: ObjectChange): DocumentOp[] {
  if (!("put" in change)) return [];

  const sheet = change.sheetId;
  switch (change.type) {
    case "note":
      return [{ op: "setNote", addr: note_of(sheet, change.put).addr, text: null }];
    case "merge":
      return [{ op: "removeMerge", sheet, merge: merge_of(change.put) }];
    case "link":
      return [{ op: "removeHyperlink", sheet, id: change.put.id }];
    case "protectedRange":
      return [{ op: "removeProtectedRange", sheet, id: change.put.id }];
  }
}

function put_operation(change: ObjectChange): DocumentOp[] {
  if (!("put" in change)) return [];

  const sheet = change.sheetId;
  switch (change.type) {
    case "note": {
      const { addr, text, visible } = note_of(sheet, change.put);

      return [{ op: "setNote", addr, text, visible: visible === true }];
    }

    case "merge":
      return [{ op: "addMerge", sheet, merge: merge_of(change.put) }];
    case "link":
      return [{ op: "setHyperlink", sheet, hyperlink: link_of(sheet, change.put) }];
    case "protectedRange":
      return [
        {
          op: "setProtectedRange",
          sheet,
          protectedRange: protected_range_of(sheet, change.put),
        },
      ];
  }
}
