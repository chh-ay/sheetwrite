// What a step writes beside the cells: notes, merges, names, rules, links and the settings of rows
// and sheets. Undo never writes one of them over a peer's work: a step leaves an item out once a
// peer wrote the same item, or moved the rows or columns it lies on.

import { type AxisChange, axisChange, indexAfterChange } from "./axis-resize.js";
import { ruleAreas } from "./conditional-format.js";
import { rangesIntersect, rebaseRangeSpan, SHEET_LAST } from "./store/ranges.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

interface Place {
  readonly range: Range;
  /** The only direction in which rows or columns move the item; both when left out. */
  readonly along?: AxisChange["axis"];
}

export interface StepItem {
  readonly kind: string;
  /** What tells items of one kind apart; left out for an item that its place tells apart. */
  readonly id?: string;
  readonly places: readonly Place[];
}

type SheetMetaOperation = Extract<DocumentOp, { op: "setSheetMeta" }>;
type SheetMetaPatch = SheetMetaOperation["patch"];

function rows(sheet: SheetId, first: number, last: number): Place {
  return {
    range: { sheet, start: { row: first, col: 0 }, end: { row: last, col: SHEET_LAST.col } },
    along: "row",
  };
}

function columns(sheet: SheetId, first: number, last: number): Place {
  return {
    range: { sheet, start: { row: 0, col: first }, end: { row: SHEET_LAST.row, col: last } },
    along: "col",
  };
}

const place = (range: Range): Place => ({ range });

function sheet_meta_places(sheet: SheetId, patch: SheetMetaPatch, key: string): Place[] {
  switch (key as keyof SheetMetaPatch) {
    case "frozenRows":
      return patch.frozenRows ? [rows(sheet, 0, patch.frozenRows - 1)] : [];
    case "frozenCols":
      return patch.frozenCols ? [columns(sheet, 0, patch.frozenCols - 1)] : [];
    case "conditionalFormats":
      return (patch.conditionalFormats ?? []).flatMap((rule) => ruleAreas(rule).map(place));
    case "rowGroups":
      return (patch.rowGroups ?? []).map(({ start, end }) => rows(sheet, start, end));
    case "sortKeys":
      return (patch.sortKeys ?? []).map(({ col }) => columns(sheet, col, col));
    case "filters":
      return (patch.filters ?? []).map(([col]) => columns(sheet, col, col));
    case "autoFilter":
      return patch.autoFilter ? [place(patch.autoFilter.range)] : [];
    case "tabColor":
      return [];
  }
}

function sheet_meta_items({ sheet, patch }: SheetMetaOperation): [key: string, item: StepItem][] {
  return Object.keys(patch).map((key) => [
    key,
    { kind: `sheet ${key}`, id: sheet, places: sheet_meta_places(sheet, patch, key) },
  ]);
}

const name_id = (name: string, scope: SheetId | undefined): string =>
  `${scope ?? ""}\n${name.toLowerCase()}`;

/** The item that an operation writes; null for cells, whole sheets and objects with their own rules. */
function item_of(operation: Exclude<DocumentOp, SheetMetaOperation>): StepItem | null {
  switch (operation.op) {
    case "setNote": {
      const { sheet, row, col } = operation.addr;
      return { kind: "note", places: [place({ sheet, start: { row, col }, end: { row, col } })] };
    }

    case "addMerge":
    case "removeMerge": {
      const { r0, c0, r1, c1 } = operation.merge;
      const range = {
        sheet: operation.sheet,
        start: { row: r0, col: c0 },
        end: { row: r1, col: c1 },
      };
      return { kind: "merge", places: [place(range)] };
    }

    case "setRowMeta":
      return { kind: "row", places: [rows(operation.sheet, operation.row, operation.row)] };

    case "setNamedRange": {
      const { name, scope, range } = operation.namedRange;
      return { kind: "name", id: name_id(name, scope), places: range ? [place(range)] : [] };
    }
    case "removeNamedRange":
      return { kind: "name", id: name_id(operation.name, operation.scope), places: [] };

    case "setHyperlink": {
      const { id, ranges, target } = operation.hyperlink;
      const places = target.kind === "internal" ? [...ranges, target.range] : ranges;
      return { kind: "link", id, places: places.map(place) };
    }
    case "removeHyperlink":
      return { kind: "link", id: operation.id, places: [] };

    case "setValidationRule":
      return { kind: "rule", id: operation.rule.id, places: [place(operation.rule.range)] };
    case "removeValidationRule":
      return { kind: "rule", id: operation.id, places: [] };

    case "setProtectedRange": {
      const { id, ranges } = operation.protectedRange;
      return { kind: "protected range", id, places: ranges.map(place) };
    }
    case "removeProtectedRange":
      return { kind: "protected range", id: operation.id, places: [] };

    case "set":
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "setRangeStyle":
    case "clearRange":
    case "permuteRows":
    case "addRows":
    case "removeRows":
    case "moveRows":
    case "addColumns":
    case "removeColumns":
    case "moveColumns":
    case "moveCells":
    case "setColumn":
    case "addSheet":
    case "removeSheet":
    case "renameSheet":
    case "moveSheet":
    case "setSheetVisibility":
    case "addTable":
    case "updateTable":
    case "removeTable":
    case "setCalculation":
    case "setExternalLinks":
    case "setRelationship":
    case "removeRelationship":
    case "setMeasure":
    case "removeMeasure":
    case "setDateTable":
    case "removeDateTable":
    case "setCalculatedColumn":
    case "removeCalculatedColumn":
    case "setHierarchy":
    case "removeHierarchy":
    case "setQuery":
    case "removeQuery":
    case "setChart":
    case "removeChart":
    case "setPivot":
    case "removePivot":
    case "setSlicer":
    case "removeSlicer":
    case "addMedia":
    case "setPicture":
    case "removePicture":
    case "setDashboardItem":
    case "removeDashboardItem":
      return null;
  }
}

export function itemsOf(operation: DocumentOp): StepItem[] {
  if (operation.op === "setSheetMeta") return sheet_meta_items(operation).map(([, item]) => item);

  const item = item_of(operation);
  return item ? [item] : [];
}

/** `operation` without the items that `left_out` names; null when none is left. */
function without_items(
  operation: DocumentOp,
  left_out: (item: StepItem) => boolean,
): DocumentOp | null {
  if (operation.op !== "setSheetMeta") {
    const item = item_of(operation);
    return item && left_out(item) ? null : operation;
  }

  const dropped = new Set(
    sheet_meta_items(operation).flatMap(([key, item]) => (left_out(item) ? [key] : [])),
  );
  if (dropped.size === 0) return operation;

  const kept = Object.entries(operation.patch).filter(([key]) => !dropped.has(key));
  return kept.length > 0 ? { ...operation, patch: Object.fromEntries(kept) } : null;
}

function range_after(range: Range, edit: AxisChange): Range | null {
  return rebaseRangeSpan(range, edit.axis === "row" ? "row" : "column", indexAfterChange(edit));
}

function moves({ range, along }: Place, edit: AxisChange): boolean {
  if (range.sheet !== edit.sheet || (along !== undefined && along !== edit.axis)) return false;

  const after = range_after(range, edit);
  const key = edit.axis;
  return after?.start[key] !== range.start[key] || after.end[key] !== range.end[key];
}

/** `operation` without the items that lie on rows or columns that a peer's `edit` moves. */
export function withoutMovedItems(operation: DocumentOp, edit: AxisChange): DocumentOp | null {
  return without_items(operation, (item) => item.places.some((place) => moves(place, edit)));
}

function item_after(item: StepItem, edit: AxisChange): StepItem {
  if (!item.places.some((at) => moves(at, edit))) return item;

  const places = item.places.flatMap((at): Place[] => {
    const range = moves(at, edit) ? range_after(at.range, edit) : at.range;
    return range ? [{ ...at, range }] : [];
  });
  return { ...item, places };
}

/** Ranges by their first row, each with the last row that it or one before it reaches. */
class RangeLookup {
  private readonly ranges: readonly Range[];
  private readonly reach: number[] = [];

  constructor(ranges: Range[]) {
    this.ranges = ranges.sort((left, right) => left.start.row - right.start.row);

    let last = -1;
    for (const { end } of this.ranges) {
      last = Math.max(last, end.row);
      this.reach.push(last);
    }
  }

  meets(range: Range): boolean {
    let [low, high] = [0, this.ranges.length];
    while (low < high) {
      const middle = (low + high) >>> 1;
      if (this.ranges[middle]!.start.row <= range.end.row) low = middle + 1;
      else high = middle;
    }

    for (let index = low - 1; index >= 0 && this.reach[index]! >= range.start.row; index--) {
      if (rangesIntersect(this.ranges[index]!, range)) return true;
    }
    return false;
  }
}

/** What a peer wrote, at one point in the user's history. */
export class PeerItems {
  private ids: Set<string> | null = null;
  private readonly places = new Map<string, RangeLookup>();

  constructor(private readonly items: readonly StepItem[]) {}

  /** Whether the peer wrote the same item: one with its kind and id, or without an id at its place. */
  has(item: StepItem): boolean {
    this.ids ??= this.look_up();
    if (item.id !== undefined) return this.ids.has(`${item.kind}\n${item.id}`);

    return item.places.some(
      ({ range }) => this.places.get(`${item.kind}\n${range.sheet}`)?.meets(range) ?? false,
    );
  }

  /** The items where they lie after a row or column edit of the user. */
  after(edit: AxisChange): PeerItems {
    const items = this.items.map((item) => item_after(item, edit));
    return items.every((item, index) => item === this.items[index]) ? this : new PeerItems(items);
  }

  private look_up(): Set<string> {
    const ids = new Set<string>();
    const ranges = new Map<string, Range[]>();

    for (const { kind, id, places } of this.items) {
      if (id !== undefined) {
        ids.add(`${kind}\n${id}`);
        continue;
      }

      for (const { range } of places) {
        const key = `${kind}\n${range.sheet}`;
        const list = ranges.get(key);
        if (list) list.push(range);
        else ranges.set(key, [range]);
      }
    }

    for (const [key, list] of ranges) this.places.set(key, new RangeLookup(list));
    return ids;
  }
}

/**
 * `operations` without the items that a peer wrote, and those items where they lie after the
 * operations.
 */
export function withoutItemsOfPeer(
  operations: readonly DocumentOp[],
  written: PeerItems,
): { kept: DocumentOp[]; written: PeerItems } {
  const kept: DocumentOp[] = [];
  let theirs = written;

  for (const operation of operations) {
    const edit = axisChange(operation);
    if (edit) {
      theirs = theirs.after(edit);
      kept.push(operation);
      continue;
    }

    const rest = without_items(operation, (item) => theirs.has(item));
    if (rest) kept.push(rest);
  }

  return { kept, written: theirs };
}
