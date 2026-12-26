/**
 * Notes, hyperlinks, merged cells and protected ranges as the engine reads and
 * writes them, and as operations and the lists of a `Sheet` hold them.
 *
 * An operation names a note or a merge by its cells, the engine by an id. See
 * `crates/document/src/document/object.rs`.
 */
import { cellA1, colToA1, labelToCol, rangeA1 } from "../a1.js";
import { getEngine } from "../engine.js";
import type { CellHyperlink, HyperlinkTarget } from "../types/cell.js";
import type { CellAddress, MergeRange, Range, SheetId } from "../types/coordinates.js";
import type { CellNote, DocumentOp, ProtectedRange, SpillHolder } from "../types/document.js";
import { normalizedRange, SHEET_LAST } from "./ranges.js";

/** `B2:C5`, or `A:C` and `1:3` for whole columns and rows. The engine reads no other spelling. */
type AreaText = string;

export interface NoteObject {
  readonly id: string;
  /** Such as `B2`. */
  readonly cell: string;
  readonly text: string;
  readonly shown?: boolean;
}

export interface MergeObject {
  readonly id: string;
  readonly area: AreaText;
}

interface LinkObject {
  readonly id: string;
  readonly areas: readonly AreaText[];
  readonly target:
    | { readonly web: string }
    | { readonly cells: { readonly sheetId: SheetId; readonly area: AreaText } }
    | { readonly broken: true };
  readonly label?: string;
}

interface ProtectedRangeObject {
  readonly id: string;
  readonly areas: readonly AreaText[];
  readonly label?: string;
  readonly permission?: string;
}

export interface SpillHolderObject {
  readonly id: string;
  readonly cell: string;
}

export interface ObjectTypes {
  note: NoteObject;
  merge: MergeObject;
  link: LinkObject;
  protectedRange: ProtectedRangeObject;
  spillHolder: SpillHolderObject;
}

export type ObjectType = keyof ObjectTypes;

export type ObjectChange = {
  [Type in ObjectType]: { readonly type: Type; readonly sheetId: SheetId } & (
    | { readonly put: ObjectTypes[Type] }
    | { readonly remove: string }
  );
}[ObjectType];

type Corners = Pick<Range, "start" | "end">;

function area_text({ start, end }: Corners): AreaText {
  if (start.col === 0 && end.col === SHEET_LAST.col) return `${start.row + 1}:${end.row + 1}`;
  if (start.row === 0 && end.row === SHEET_LAST.row) {
    return `${colToA1(start.col)}:${colToA1(end.col)}`;
  }

  return rangeA1(start, end);
}

const SHEET_FIRST = { row: 0, col: 0 };

/** The cell of `B2`. A whole column or row, `B` or `2`, takes its other part from `whole_line`. */
function corner_of(text: string, whole_line: { row: number; col: number }) {
  let end = 0;
  while (end < text.length && text.charCodeAt(end) >= 65) end += 1;

  return {
    row: end === text.length ? whole_line.row : Number(text.slice(end)) - 1,
    col: end === 0 ? whole_line.col : labelToCol(text.slice(0, end)),
  };
}

function corners_of(area: AreaText): Corners {
  const colon = area.indexOf(":");
  const first = colon < 0 ? area : area.slice(0, colon);
  const last = colon < 0 ? area : area.slice(colon + 1);

  return { start: corner_of(first, SHEET_FIRST), end: corner_of(last, SHEET_LAST) };
}

const area_of = (range: Range): AreaText => area_text(normalizedRange(range));

export const rangeOf = (sheet: SheetId, area: AreaText): Range => ({
  sheet,
  ...corners_of(area),
});

export const mergeArea = ({ r0, c0, r1, c1 }: MergeRange): AreaText =>
  area_text({ start: { row: r0, col: c0 }, end: { row: r1, col: c1 } });

export function mergeOf({ area }: MergeObject): MergeRange {
  const { start, end } = corners_of(area);

  return { r0: start.row, c0: start.col, r1: end.row, c1: end.col };
}

export const noteOf = (sheet: SheetId, note: NoteObject): CellNote => ({
  addr: { sheet, ...corner_of(note.cell, SHEET_FIRST) },
  text: note.text,
  ...(note.shown ? { visible: true } : {}),
});

function link_target(target: LinkObject["target"]): HyperlinkTarget {
  if ("web" in target) return { kind: "external", url: target.web };
  if ("cells" in target) {
    return { kind: "internal", range: rangeOf(target.cells.sheetId, target.cells.area) };
  }

  return { kind: "broken" };
}

export const linkOf = (sheet: SheetId, link: LinkObject): CellHyperlink => ({
  id: link.id,
  ranges: link.areas.map((area) => rangeOf(sheet, area)),
  target: link_target(link.target),
  ...(link.label === undefined ? {} : { display: link.label }),
});

export const protectedRangeOf = (sheet: SheetId, object: ProtectedRangeObject): ProtectedRange => ({
  id: object.id,
  ranges: object.areas.map((area) => rangeOf(sheet, area)),
  ...(object.label === undefined ? {} : { label: object.label }),
  ...(object.permission === undefined ? {} : { permissionKey: object.permission }),
});

export const noteObject = (
  id: string,
  addr: CellAddress,
  text: string,
  shown: boolean,
): NoteObject => ({
  id,
  cell: cellA1(addr.row, addr.col),
  text: text.toWellFormed(),
  ...(shown ? { shown } : {}),
});

// The document has no empty texts: none and an empty one mean the same.

export function linkObject({ id, ranges, target, display }: CellHyperlink): LinkObject {
  const stored: LinkObject["target"] =
    target.kind === "external"
      ? { web: target.url }
      : target.kind === "internal"
        ? { cells: { sheetId: target.range.sheet, area: area_of(target.range) } }
        : { broken: true };

  return {
    id,
    areas: ranges.map(area_of),
    target: stored,
    ...(display ? { label: display.toWellFormed() } : {}),
  };
}

export const protectedRangeObject = (range: ProtectedRange): ProtectedRangeObject => ({
  id: range.id,
  areas: range.ranges.map(area_of),
  ...(range.label ? { label: range.label.toWellFormed() } : {}),
  ...(range.permissionKey ? { permission: range.permissionKey.toWellFormed() } : {}),
});

export const spillHolderOf = ({ cell }: SpillHolderObject): SpillHolder =>
  corner_of(cell, SHEET_FIRST);

const spill_holder_operation = (
  sheet: SheetId,
  object: SpillHolderObject,
  holds: boolean,
): DocumentOp => ({ op: "setSpillHolders", sheet, cells: [{ ...spillHolderOf(object), holds }] });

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
    case "spillHolder":
      return [spill_holder_operation(sheet, change.put, true)];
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
    case "spillHolder":
      return [spill_holder_operation(sheet, change.put, false)];
  }
}

/** The protected ranges of a sheet after `move`, a move of cells on that sheet. */
export function protectedRangesAfterMove(
  ranges: readonly ProtectedRange[],
  move: Extract<DocumentOp, { op: "moveCells" }>,
): readonly ProtectedRange[] {
  const { sheet, start, end } = normalizedRange(move.range);
  if (ranges.length === 0 || move.to.sheet !== sheet) return ranges;

  const changes = ranges.map((range) => ({
    type: "protectedRange",
    sheetId: sheet,
    put: protectedRangeObject(range),
  }));
  const size = [end.row - start.row + 1, end.col - start.col + 1];
  const kind = move.shift === true ? 7 : 6;
  const edit = [kind, start.row, start.col, ...size, move.to.row, move.to.col];
  const after = getEngine().objectChangesAfterEdit(
    JSON.stringify(changes),
    sheet,
    Uint32Array.from(edit),
  );
  if (after === undefined) return ranges;

  return (JSON.parse(after) as ObjectChange[])
    .flatMap(putOperation)
    .flatMap((operation) =>
      operation.op === "setProtectedRange" ? [operation.protectedRange] : [],
    );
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

    case "setSpillHolders": {
      const cells = operation.cells.flatMap(({ row, col, holds }) => {
        const put = { id: UNNAMED, cell: cellA1(row, col) };
        const moved = after({ type: "spillHolder", sheetId: operation.sheet, put });
        const [found] = moved ? putOperation(moved) : [];

        return found?.op === "setSpillHolders" ? found.cells.map((at) => ({ ...at, holds })) : [];
      });

      return cells.length > 0 ? { ...operation, cells } : null;
    }

    default:
      return operation;
  }
}
