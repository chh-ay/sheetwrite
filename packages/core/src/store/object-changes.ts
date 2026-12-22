/**
 * Notes, hyperlinks, merged cells and protected ranges as the engine reads and
 * writes them, and as operations and the lists of a `Sheet` hold them.
 *
 * An operation names a note or a merge by its cells, the engine by an id. See
 * `crates/document/src/object.rs`.
 */
import { getEngine } from "../engine.js";
import type { CellHyperlink, HyperlinkTarget } from "../types/cell.js";
import type { CellAddress, MergeRange, Range, SheetId } from "../types/coordinates.js";
import type { CellNote, DocumentOp, ProtectedRange } from "../types/document.js";
import { normalizedRange } from "./ranges.js";

export interface CellPosition {
  readonly rowIndex: number;
  readonly columnIndex: number;
}

export interface CellArea {
  readonly first: CellPosition;
  readonly last: CellPosition;
}

export interface NoteObject {
  readonly id: string;
  readonly cell: CellPosition;
  readonly text: string;
  readonly shown?: boolean;
}

export interface MergeObject {
  readonly id: string;
  readonly area: CellArea;
}

interface LinkObject {
  readonly id: string;
  readonly areas: readonly CellArea[];
  readonly target:
    | { readonly web: string }
    | { readonly cells: CellArea & { readonly sheetId: SheetId } }
    | { readonly broken: true };
  readonly label?: string;
}

interface ProtectedRangeObject {
  readonly id: string;
  readonly areas: readonly CellArea[];
  readonly label?: string;
  readonly permission?: string;
}

export interface ObjectTypes {
  note: NoteObject;
  merge: MergeObject;
  link: LinkObject;
  protectedRange: ProtectedRangeObject;
}

export type ObjectType = keyof ObjectTypes;

export type ObjectChange = {
  [Type in ObjectType]: { readonly type: Type; readonly sheetId: SheetId } & (
    | { readonly put: ObjectTypes[Type] }
    | { readonly remove: string }
  );
}[ObjectType];

export const cellPosition = (cell: { row: number; col: number }): CellPosition => ({
  rowIndex: cell.row,
  columnIndex: cell.col,
});

function area_of(range: Range): CellArea {
  const { start, end } = normalizedRange(range);

  return { first: cellPosition(start), last: cellPosition(end) };
}

const range_of = (sheet: SheetId, { first, last }: CellArea): Range => ({
  sheet,
  start: { row: first.rowIndex, col: first.columnIndex },
  end: { row: last.rowIndex, col: last.columnIndex },
});

export const mergeArea = (merge: MergeRange): CellArea => ({
  first: { rowIndex: merge.r0, columnIndex: merge.c0 },
  last: { rowIndex: merge.r1, columnIndex: merge.c1 },
});

export const mergeOf = ({ area: { first, last } }: MergeObject): MergeRange => ({
  r0: first.rowIndex,
  c0: first.columnIndex,
  r1: last.rowIndex,
  c1: last.columnIndex,
});

export const noteOf = (sheet: SheetId, note: NoteObject): CellNote => ({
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

export const linkOf = (sheet: SheetId, link: LinkObject): CellHyperlink => ({
  id: link.id,
  ranges: link.areas.map((area) => range_of(sheet, area)),
  target: link_target(link.target),
  ...(link.label === undefined ? {} : { display: link.label }),
});

export const protectedRangeOf = (sheet: SheetId, object: ProtectedRangeObject): ProtectedRange => ({
  id: object.id,
  ranges: object.areas.map((area) => range_of(sheet, area)),
  ...(object.label === undefined ? {} : { label: object.label }),
  ...(object.permission === undefined ? {} : { permissionKey: object.permission }),
});

export const noteObject = (
  id: string,
  addr: CellAddress,
  text: string,
  shown: boolean,
): NoteObject => ({ id, cell: cellPosition(addr), text, ...(shown ? { shown } : {}) });

// The document has no empty texts: none and an empty one mean the same.

export function linkObject({ id, ranges, target, display }: CellHyperlink): LinkObject {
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
    ...(display ? { label: display } : {}),
  };
}

export const protectedRangeObject = (range: ProtectedRange): ProtectedRangeObject => ({
  id: range.id,
  areas: range.ranges.map(area_of),
  ...(range.label ? { label: range.label } : {}),
  ...(range.permissionKey ? { permission: range.permissionKey } : {}),
});

/** The operation that puts back an object, once its cells are back. */
export function putOperation(change: ObjectChange): DocumentOp[] {
  if (!("put" in change)) return [];

  const sheet = change.sheetId;
  switch (change.type) {
    case "note": {
      const { addr, text, visible } = noteOf(sheet, change.put);

      return [{ op: "setNote", addr, text, visible: visible === true }];
    }

    case "merge":
      return [{ op: "addMerge", sheet, merge: mergeOf(change.put) }];
    case "link":
      return [{ op: "setHyperlink", sheet, hyperlink: linkOf(sheet, change.put) }];
    case "protectedRange":
      return [
        { op: "setProtectedRange", sheet, protectedRange: protectedRangeOf(sheet, change.put) },
      ];
  }
}

/** The operation that takes away an object which is there as `change` puts it. */
export function removeOperation(change: ObjectChange): DocumentOp[] {
  if (!("put" in change)) return [];

  const sheet = change.sheetId;
  switch (change.type) {
    case "note":
      return [{ op: "setNote", addr: noteOf(sheet, change.put).addr, text: null }];
    case "merge":
      return [{ op: "removeMerge", sheet, merge: mergeOf(change.put) }];
    case "link":
      return [{ op: "removeHyperlink", sheet, id: change.put.id }];
    case "protectedRange":
      return [{ op: "removeProtectedRange", sheet, id: change.put.id }];
  }
}

/** Stands for the id and text that an operation on a note or merge leaves out. */
const UNNAMED = "0";

/**
 * A saved operation on a note, link, merge or protected range after a later edit
 * of `sheet`, by the engine's own rule for the objects themselves. `edit` is what
 * `formulaAfterEdit` takes. Null when its cells are gone, or when the edit would
 * have torn its merge.
 */
export function objectOperationAfterEdit(
  operation: DocumentOp,
  sheet: SheetId,
  edit: Uint32Array,
): DocumentOp | null {
  const after = (change: ObjectChange): ObjectChange | undefined => {
    const changes = getEngine().objectChangesAfterEdit(JSON.stringify([change]), sheet, edit);

    // An operation that the document refuses has no place there to follow.
    return changes === undefined ? change : (JSON.parse(changes) as ObjectChange[])[0];
  };

  switch (operation.op) {
    case "setNote": {
      const put = noteObject(UNNAMED, operation.addr, UNNAMED, false);
      const moved = after({ type: "note", sheetId: operation.addr.sheet, put });
      const [found] = moved ? putOperation(moved) : [];

      return found?.op === "setNote" ? { ...operation, addr: found.addr } : null;
    }

    case "addMerge":
    case "removeMerge": {
      const put = { id: UNNAMED, area: mergeArea(operation.merge) };
      const moved = after({ type: "merge", sheetId: operation.sheet, put });
      const [found] = moved ? putOperation(moved) : [];

      return found?.op === "addMerge" ? { ...operation, merge: found.merge } : null;
    }

    case "setHyperlink": {
      const put = linkObject(operation.hyperlink);
      const moved = after({ type: "link", sheetId: operation.sheet, put });

      return moved ? (putOperation(moved)[0] ?? null) : null;
    }

    case "setProtectedRange": {
      const put = protectedRangeObject(operation.protectedRange);
      const moved = after({ type: "protectedRange", sheetId: operation.sheet, put });

      return moved ? (putOperation(moved)[0] ?? null) : null;
    }

    default:
      return operation;
  }
}
