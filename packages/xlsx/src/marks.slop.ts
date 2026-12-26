// Really wanted: `crates/xlsx/src/marks.rs`, when the engine reads the hidden sheet itself.
//
// Marks let Sheetwrite's own data find its cells after another program has moved them. Hidden names
// list areas of a sheet, and Excel and LibreOffice move each area with its cells. The hidden sheet
// says what each area is. The format stays when this file goes.

import type { Column, ProtectedRange, SheetSnapshot, WorkbookSnapshot } from "@sheetwrite/core";
import { colToA1, sheetNameKey } from "@sheetwrite/core/codec";

import { canonicalValue } from "./canonical-json.js";
import { areaA1, type CellRect } from "./cell-reference.js";
import { uniqueSheetId } from "./reader-sidecar.js";
import { boundedErrorText, emitWarning, type XlsxCodecContext } from "./resources.js";
import { quotedSheet } from "./writer-cells.js";
import {
  decodeXstring,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
} from "./xml.js";

const PREFIX = "_sheetwrite_marks_";

/**
 * Excel can't save a workbook with a name of more than 8,191 characters, and a name grows when
 * somebody gives the sheet a longer one. An area takes at most 89: 62 for the sheet, 25 for the
 * cells, `!` and a comma. When the sheet moves to another workbook, a link such as `[1]` comes on top,
 * and 80 areas leave room for a link of 13 characters.
 */
const AREAS_PER_NAME = 80;

const ROWS = 1_048_576;
const COLUMNS = 16_384;

/** What an area belongs to: a column by its place in the saved list, all others by their ID. */
type Owner =
  | { readonly column: number }
  | { readonly lock: string; readonly range: number }
  | { readonly rule: string }
  | { readonly pivot: string };

type Mark = Owner & { readonly sheet: string };

const KNOWN_OWNERS = ["column", "lock", "rule", "pivot"];

/** What the areas of each name are, in their order. */
export type SavedMarks = Readonly<Record<string, readonly Mark[]>>;

/** The same text for the same mark; the hidden sheet has the fields in another order. */
const key_of = (mark: Mark): string => JSON.stringify(canonicalValue(mark));

/** The marks in the hidden sheet's text, of which nothing is sure in a damaged file. */
export function slop_read_marks(value: unknown): SavedMarks {
  const is_mark = (mark: unknown): mark is Mark =>
    typeof mark === "object" && mark !== null && "sheet" in mark && typeof mark.sheet === "string";
  if (typeof value !== "object" || value === null) return {};
  return Object.fromEntries(
    Object.entries(value).flatMap(([name, marks]): [string, Mark[]][] =>
      Array.isArray(marks) && marks.every(is_mark) ? [[name, marks]] : [],
    ),
  );
}

interface MarkedArea {
  readonly mark: Mark;
  readonly area: CellRect;
}

interface PlacedArea {
  readonly sheet: string;
  readonly area: CellRect;
}

const rect_of = ({ start, end }: ProtectedRange["ranges"][number]): CellRect => ({
  r0: Math.min(start.row, end.row),
  c0: Math.min(start.col, end.col),
  r1: Math.max(start.row, end.row),
  c1: Math.max(start.col, end.col),
});

const column_area = (col: number): CellRect => ({ r0: 0, c0: col, r1: ROWS - 1, c1: col });

/** What every column has, or the file says itself. */
const NO_REASON_FOR_A_MARK: ReadonlySet<string> = new Set<keyof Column>([
  "key",
  "header",
  "width",
  "visible",
  "numberFormat",
  "cellStyle",
]);

/** Whether the hidden sheet knows something about the column that the file can't say. */
function is_own_column(sheet: SheetSnapshot, column: Column, col: number): boolean {
  return (
    column.key !== `column${col + 1}` ||
    column.header !== colToA1(col) ||
    Object.entries(column).some(
      ([field, value]) => value !== undefined && !NO_REASON_FOR_A_MARK.has(field),
    ) ||
    (sheet.sortKeys ?? []).some((sort_key) => sort_key.col === col) ||
    (sheet.filters ?? []).some(([filtered]) => filtered === col)
  );
}

function marked_areas(sheet: SheetSnapshot, native_pivots: ReadonlySet<string>): MarkedArea[] {
  if (sheet.kind === "dashboard") return [];

  const { id } = sheet;
  return [
    ...sheet.columns.flatMap((column, col) =>
      is_own_column(sheet, column, col)
        ? [{ mark: { sheet: id, column: col }, area: column_area(col) }]
        : [],
    ),
    ...(sheet.protectedRanges ?? []).flatMap((lock) =>
      lock.ranges.map((range, index) => ({
        mark: { sheet: id, lock: lock.id, range: index },
        area: rect_of(range),
      })),
    ),
    ...(sheet.validationRules ?? []).map((rule) => ({
      mark: { sheet: id, rule: rule.id },
      area: rect_of(rule.range),
    })),
    // Excel's own PivotTables are found by their names.
    ...(sheet.pivots ?? [])
      .filter((pivot) => !native_pivots.has(pivot.id))
      .map(({ id: pivot, anchor: { row, col } }) => ({
        mark: { sheet: id, pivot },
        area: { r0: row, c0: col, r1: row, c1: col },
      })),
  ];
}

function area_text({ r0, c0, r1, c1 }: CellRect): string {
  const [first, last] = [colToA1(c0), colToA1(c1)];
  if (r0 === 0 && r1 === ROWS - 1) return `$${first}:$${last}`;
  return `$${first}$${r0 + 1}:$${last}$${r1 + 1}`;
}

/**
 * The hidden names for `sheets`, each with its text, and what their areas are. `workbook` tells them
 * from those of another workbook, whose sheet somebody may copy into this one.
 */
export function slop_marks_of(
  sheets: readonly SheetSnapshot[],
  native_pivots: ReadonlySet<string>,
  workbook: string,
): { names: { name: string; text: string }[]; marks: SavedMarks } {
  const names: { name: string; text: string }[] = [];
  const marks: Record<string, Mark[]> = {};
  for (const sheet of sheets) {
    const marked = marked_areas(sheet, native_pivots);
    const place = quotedSheet(sheet.name);
    for (let start = 0; start < marked.length; start += AREAS_PER_NAME) {
      const listed = marked.slice(start, start + AREAS_PER_NAME);
      const name = `${PREFIX}${workbook}_${names.length + 1}`;
      names.push({ name, text: listed.map(({ area }) => `${place}!${area_text(area)}`).join(",") });
      marks[name] = listed.map(({ mark }) => mark);
    }
  }
  return { names, marks };
}

/** Whether a hidden name of a file is a mark, which is no name of the document. */
export function slop_is_mark(name: string): boolean {
  return name.startsWith(PREFIX);
}

/**
 * The areas of a name's text, at the commas outside quotes. `null` for one that has no cells here:
 * `#REF!`, with or without a sheet, and `[1]Orders!$A$1`, whose sheet is in another workbook now.
 */
function areas_of(text: string): (PlacedArea | null)[] | undefined {
  const parts = text.match(/(?:'(?:[^']|'')*'|[^',])+/gu) ?? [];
  const areas: (PlacedArea | null)[] = [];
  for (const part of parts) {
    if (part.endsWith("#REF!") || /^'?\[/u.test(part)) {
      areas.push(null);
      continue;
    }

    const read =
      /^(?:'((?:[^']|'')+)'|([^!']+))!\$?([A-Z]{1,3})?\$?(\d+)?(?::\$?([A-Z]{1,3})?\$?(\d+)?)?$/u.exec(
        part,
      );
    if (!read) return undefined;

    const [, quoted, plain, first, top, last = first, bottom = top] = read;
    const area = {
      r0: top === undefined ? 0 : Number(top) - 1,
      c0: first === undefined ? 0 : column_number(first),
      r1: bottom === undefined ? ROWS - 1 : Number(bottom) - 1,
      c1: last === undefined ? COLUMNS - 1 : column_number(last),
    };
    areas.push({ sheet: quoted?.replaceAll("''", "'") ?? plain ?? "", area });
  }
  return areas;
}

function column_number(letters: string): number {
  let number = 0;
  for (const letter of letters) number = number * 26 + letter.charCodeAt(0) - 64;
  return number - 1;
}

interface FileMark {
  readonly name: string;
  readonly text: string;
  /** The place of its sheet, for a name that Excel copied along with a sheet. */
  readonly copiedTo: number | undefined;
}

function marks_in(workbook_root: XmlElement): FileMark[] {
  const names = xmlChild(workbook_root, "definedNames");
  return (names ? xmlChildren(names, "definedName") : []).flatMap((element) => {
    const name = decodeXstring(xmlAttribute(element, "name") ?? "");
    if (!xmlBoolean(xmlAttribute(element, "hidden")) || !slop_is_mark(name)) return [];
    const local = xmlAttribute(element, "localSheetId");
    return [
      {
        name,
        text: decodeXstring(element.text),
        copiedTo: local === undefined ? undefined : Number(local),
      },
    ];
  });
}

interface Found {
  readonly mark: Mark;
  /** Where the area is now, or `null` when its cells are gone. */
  readonly now: PlacedArea | null;
}

/** Where the marked areas of `name` are, or nothing when the list doesn't fit what is saved. */
function found_in(file_mark: FileMark, saved: SavedMarks): Found[] | undefined {
  const marks = saved[file_mark.name];
  const areas = areas_of(file_mark.text);
  if (!marks || areas?.length !== marks.length) return undefined;
  return marks.map((mark, index) => ({ mark, now: areas[index] ?? null }));
}

const range_on = (sheet: string, { r0, c0, r1, c1 }: CellRect) => ({
  sheet,
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});

function is_same(left: CellRect, right: CellRect): boolean {
  return (
    left.r0 === right.r0 && left.c0 === right.c0 && left.r1 === right.r1 && left.c1 === right.c1
  );
}

/** Whether nothing has moved, as in every file that Sheetwrite itself has written last. */
function are_unmoved(found: readonly Found[], snapshot: WorkbookSnapshot): boolean {
  const before = new Map(
    snapshot.sheets.flatMap((sheet) =>
      marked_areas(sheet, new Set()).map(
        ({ mark, area }) => [key_of(mark), { sheet: sheet.name, area }] as const,
      ),
    ),
  );
  return found.every(({ mark, now }) => {
    const place = before.get(key_of(mark));
    // An entry that couldn't be read is left out already.
    return (
      place === undefined ||
      (now !== null &&
        sheetNameKey(now.sheet) === sheetNameKey(place.sheet) &&
        is_same(now.area, place.area))
    );
  });
}

/** `saved` with only what is marked, at the places where it is on the sheet `name` now. */
function sheet_at(
  saved: SheetSnapshot,
  id: string,
  name: string,
  found: readonly Found[],
): SheetSnapshot {
  const here = found.flatMap(({ mark, now }) =>
    now !== null && sheetNameKey(now.sheet) === sheetNameKey(name)
      ? [{ mark, area: now.area }]
      : [],
  );
  const columns: Column[] = [];
  const column_at = new Map<number, number>();
  for (const { mark, area } of here) {
    const column = "column" in mark ? saved.columns[mark.column] : undefined;
    if (!("column" in mark) || !column) continue;
    columns[area.c0] = column;
    column_at.set(mark.column, area.c0);
  }

  const locks = (saved.protectedRanges ?? []).flatMap((lock) => {
    const ranges = here.flatMap(({ mark, area }) =>
      "lock" in mark && mark.lock === lock.id ? [range_on(id, area)] : [],
    );
    return ranges.length > 0 ? [{ ...lock, ranges }] : [];
  });
  const rules = (saved.validationRules ?? []).flatMap((rule) =>
    here.flatMap(({ mark, area }) =>
      "rule" in mark && mark.rule === rule.id ? [{ ...rule, range: range_on(id, area) }] : [],
    ),
  );
  const pivots = (saved.pivots ?? []).flatMap((pivot) => {
    const is_its = ({ mark }: { mark: Mark }) => "pivot" in mark && mark.pivot === pivot.id;
    const moved = here.find(is_its);
    if (moved) return [{ ...pivot, anchor: { row: moved.area.r0, col: moved.area.c0 } }];
    // Excel's own PivotTables have no mark and are at home. One with a mark went with its cells.
    return id !== saved.id || found.some(is_its) ? [] : [pivot];
  });
  const sort_keys = (saved.sortKeys ?? []).flatMap((key) => {
    const col = column_at.get(key.col);
    return col === undefined ? [] : [{ ...key, col }];
  });
  const filters = (saved.filters ?? []).flatMap(([col, filter]): [number, typeof filter][] => {
    const now = column_at.get(col);
    return now === undefined ? [] : [[now, filter]];
  });
  const {
    protectedRanges: _locks,
    validationRules: _rules,
    pivots: _pivots,
    sortKeys: _sort_keys,
    filters: _filters,
    ...rest
  } = saved;
  return {
    ...rest,
    id,
    name,
    columns,
    ...(locks.length > 0 ? { protectedRanges: locks } : {}),
    ...(rules.length > 0 ? { validationRules: rules } : {}),
    ...(pivots.length > 0 ? { pivots } : {}),
    ...(sort_keys.length > 0 ? { sortKeys: sort_keys } : {}),
    ...(filters.length > 0 ? { filters } : {}),
  };
}

/** The sheet that most of the areas are on. */
function most_common_sheet(places: readonly (PlacedArea | null)[]): string | undefined {
  const counts = new Map<string, number>();
  for (const place of places) {
    if (place) counts.set(place.sheet, (counts.get(place.sheet) ?? 0) + 1);
  }
  return [...counts].sort(([, left], [, right]) => right - left)[0]?.[0];
}

/**
 * The name that each saved sheet has in the file, by its ID. Its columns say it, as somebody can give
 * its old name to another sheet. Without marked columns it's the old name, and if no sheet has that,
 * the one where its other areas are. A sheet without a name here is gone.
 */
function names_in_file(
  sheets: readonly SheetSnapshot[],
  found: readonly Found[],
  file_names: ReadonlySet<string>,
): Map<string, string> {
  const by_columns = new Map<string, string>();
  for (const { id } of sheets) {
    const columns = found.filter(({ mark }) => mark.sheet === id && "column" in mark);
    const name = most_common_sheet(columns.map(({ now }) => now));
    if (name !== undefined) by_columns.set(id, name);
  }

  const names = new Map<string, string>();
  const taken = new Set<string>();
  const take = (id: string, name: string): void => {
    names.set(id, name);
    taken.add(sheetNameKey(name));
  };
  const is_free = (name: string): boolean =>
    file_names.has(sheetNameKey(name)) && !taken.has(sheetNameKey(name));
  // A sheet whose columns are where they were comes before one whose columns were cut to it.
  for (const { id, name } of sheets) {
    if (sheetNameKey(by_columns.get(id) ?? "") === sheetNameKey(name)) take(id, name);
  }
  for (const { id } of sheets) {
    const name = by_columns.get(id);
    if (!names.has(id) && name !== undefined && is_free(name)) take(id, name);
  }
  for (const { id, name } of sheets) {
    if (!names.has(id) && is_free(name)) take(id, name);
  }
  const saved_names = new Set(sheets.map(({ name }) => sheetNameKey(name)));
  for (const { id } of sheets) {
    if (names.has(id)) continue;
    const others = found.flatMap(({ mark, now }) =>
      mark.sheet === id && now !== null && !saved_names.has(sheetNameKey(now.sheet)) ? [now] : [],
    );
    const renamed = most_common_sheet(others);
    if (renamed !== undefined && is_free(renamed)) take(id, renamed);
  }
  return names;
}

/** The parts of `locks` whose cells are gone, of a sheet that isn't in the file any more. */
function gone_locks(sheet: SheetSnapshot, found: readonly Found[]): ProtectedRange[] {
  return (sheet.protectedRanges ?? []).flatMap((lock) => {
    const ranges = lock.ranges.filter((_, index) =>
      found.some(
        ({ mark, now }) =>
          now === null && "lock" in mark && mark.lock === lock.id && mark.range === index,
      ),
    );
    return ranges.length > 0 ? [{ ...lock, ranges }] : [];
  });
}

/** Names the areas of locks whose cells are gone. The warning about a sheet that is gone is another one. */
function warn_of_gone_locks(
  snapshot: WorkbookSnapshot,
  found: readonly Found[],
  names: ReadonlyMap<string, string>,
  context: XlsxCodecContext,
): void {
  const gone = found.flatMap(({ mark, now }) => {
    const sheet = snapshot.sheets.find(({ id }) => id === mark.sheet);
    if (now !== null || !sheet || !("lock" in mark) || !names.has(mark.sheet)) return [];
    const lock = sheet.protectedRanges?.find(({ id }) => id === mark.lock);
    const range = lock?.ranges[mark.range];
    return lock && range ? [`${sheet.name}: ${lock.label ?? lock.id} (${areaA1(range)})`] : [];
  });
  if (gone.length === 0) return;

  emitWarning(context, {
    code: "invalid-metadata",
    message: boundedErrorText(
      `These areas are no longer protected, because their cells were deleted or others were pasted over them: ${gone.join("; ")}`,
    ),
    lost: boundedErrorText(`Protection: ${gone.join("; ")}`),
  });
}

/** Names marks that belong to no saved data: of a hidden sheet that is gone, or of another workbook. */
function warn_of_foreign_marks(
  marks: readonly FileMark[],
  saved: SavedMarks,
  has_saved_data: boolean,
  context: XlsxCodecContext,
): void {
  if (marks.every(({ name }) => saved[name] !== undefined)) return;

  emitWarning(context, {
    code: "invalid-metadata",
    message: has_saved_data
      ? "A sheet comes from another Sheetwrite workbook. Its protected ranges and the keys of its columns stayed there"
      : "Another program has removed Sheetwrite's own data from the file, such as protected ranges and the keys of columns",
    lost: has_saved_data
      ? "Protected ranges and column keys of a sheet from another workbook"
      : "Protected ranges and column keys",
  });
}

/** Says once that a newer version has marked something that this one doesn't know. */
function warn_of_unknown_marks(saved: SavedMarks, context: XlsxCodecContext): void {
  const is_known = (mark: Mark) => KNOWN_OWNERS.some((owner) => owner in mark);
  if (Object.values(saved).flat().every(is_known)) return;

  emitWarning(context, {
    code: "invalid-metadata",
    message:
      "A newer version of Sheetwrite saved data in this file whose place this version can't read, so it may be on other cells now",
  });
}

/**
 * The saved data at the places where the file has its cells now. `isPlaced` says whether all marks were
 * found; without them the data is at its old places.
 */
export function slop_saved_data_at_its_cells(
  snapshot: WorkbookSnapshot | null,
  saved: SavedMarks,
  workbook_root: XmlElement,
  sheet_names: readonly string[],
  context: XlsxCodecContext,
): { snapshot: WorkbookSnapshot | null; isPlaced: boolean } {
  const in_file = marks_in(workbook_root);
  warn_of_foreign_marks(in_file, saved, snapshot !== null, context);
  if (snapshot === null) return { snapshot, isPlaced: false };
  warn_of_unknown_marks(saved, context);

  const originals = in_file.filter(({ copiedTo: copied_to }) => copied_to === undefined);
  const lists = Object.keys(saved).map((name) => {
    const file_mark = originals.find((candidate) => candidate.name === name);
    return file_mark && found_in(file_mark, saved);
  });
  const found = lists.flatMap((list) => list ?? []);
  const is_placed = lists.length > 0 && lists.every((list) => list !== undefined);
  if (!is_placed) return { snapshot, isPlaced: false };

  const copies = in_file.filter(
    ({ name, copiedTo: copied_to }) => copied_to !== undefined && saved[name] !== undefined,
  );
  if (copies.length === 0 && are_unmoved(found, snapshot)) return { snapshot, isPlaced: true };

  const file_names = new Set(sheet_names.map(sheetNameKey));
  const names = names_in_file(snapshot.sheets, found, file_names);
  warn_of_gone_locks(snapshot, found, names, context);

  const used_ids = new Set(snapshot.sheets.map(({ id }) => id));
  const sheets = snapshot.sheets.map((sheet) => {
    if (sheet.kind === "dashboard") return sheet;
    const own = found.filter(({ mark }) => mark.sheet === sheet.id);
    const name = names.get(sheet.id);
    if (name === undefined) return left_without_cells(sheet, own, file_names);
    return own.length > 0 || name !== sheet.name ? sheet_at(sheet, sheet.id, name, own) : sheet;
  });
  // What somebody has cut and pasted on another sheet.
  for (const saved_sheet of snapshot.sheets) {
    const home = names.get(saved_sheet.id) ?? "";
    const away = found.filter(
      ({ mark, now }) =>
        mark.sheet === saved_sheet.id &&
        now !== null &&
        sheetNameKey(now.sheet) !== sheetNameKey(home),
    );
    for (const name of new Set(away.map(({ now }) => now?.sheet ?? ""))) {
      const index = sheets.findIndex(
        (sheet) => sheet.order !== NOT_IN_FILE && sheetNameKey(sheet.name) === sheetNameKey(name),
      );
      const target = sheets[index];
      const id = target?.id ?? uniqueSheetId(name, sheets.length, used_ids);
      const moved = sheet_at(saved_sheet, id, name, away);
      if (target) sheets[index] = joined(target, moved, saved_sheet.id);
      else sheets.push(new_sheet(id, name, sheets.length, moved));
    }
  }
  // A copied sheet has the locks, keys and languages of the one it comes from, as our own copy has.
  for (const place of new Set(copies.map(({ copiedTo: copied_to }) => copied_to))) {
    const name = sheet_names[place ?? -1];
    if (name === undefined) continue;
    const lists_on_copy = copies
      .filter(({ copiedTo: copied_to }) => copied_to === place)
      .map((copy) => found_in(copy, saved));
    if (lists_on_copy.includes(undefined)) warn_of_unlocked_copy(name, context);
    const on_copy = lists_on_copy.flatMap((list) => list ?? []);
    const source = snapshot.sheets.find(({ id }) => id === on_copy[0]?.mark.sheet);
    if (!source) continue;
    const id = uniqueSheetId(name, sheets.length, used_ids);
    // A copy of a PivotTable that only Sheetwrite knows would have the same ID.
    const { pivots: _pivots, ...copied } = sheet_at(source, id, name, on_copy);
    sheets.push(new_sheet(id, name, sheets.length, copied));
  }
  return { snapshot: { ...snapshot, sheets }, isPlaced: true };
}

function warn_of_unlocked_copy(name: string, context: XlsxCodecContext): void {
  emitWarning(context, {
    code: "invalid-metadata",
    message: boundedErrorText(
      `${name} is a copy of a sheet with Sheetwrite's own data, such as protected ranges, and its marks don't fit that data any more`,
    ),
    sheet: name,
    lost: boundedErrorText(`Protected ranges and column keys of the copied sheet ${name}`),
  });
}

/** The place of a saved sheet that no sheet of the file is any more. */
const NOT_IN_FILE = -1;

/**
 * `sheet`, which no sheet of the file is any more, for the warning that names its locks. Without marked
 * cells it may still be the one at its place, as before.
 */
function left_without_cells(
  sheet: SheetSnapshot,
  own: readonly Found[],
  file_names: ReadonlySet<string>,
): SheetSnapshot {
  // Another sheet can have its name now, and must not take what was saved for it.
  let name = sheet.name;
  while (file_names.has(sheetNameKey(name))) name = `${name} (before)`;
  if (own.length === 0) return { ...sheet, name };

  const { protectedRanges: _locks, ...rest } = sheet;
  const locks = gone_locks(sheet, own);
  return {
    ...rest,
    name,
    order: NOT_IN_FILE,
    ...(locks.length > 0 ? { protectedRanges: locks } : {}),
  };
}

/** `target` with what was cut from the sheet `from` and pasted there. */
function joined(target: SheetSnapshot, moved: SheetSnapshot, from: string): SheetSnapshot {
  const with_ids = <Entry extends { id: string }>(
    there: readonly Entry[] = [],
    added: readonly Entry[] = [],
  ): Entry[] => {
    const taken = new Set(there.map(({ id }) => id));
    return [
      ...there,
      ...added.map((entry) =>
        taken.has(entry.id) ? { ...entry, id: `${entry.id}-from-${from}` } : entry,
      ),
    ];
  };
  const columns = [...target.columns];
  for (const [col, column] of moved.columns.entries()) {
    const there = columns[col];
    if (column && !(there && is_own_column(target, there, col))) columns[col] = column;
  }
  const locks = with_ids(target.protectedRanges, moved.protectedRanges);
  const rules = with_ids(target.validationRules, moved.validationRules);
  const pivots = with_ids(target.pivots, moved.pivots);
  return {
    ...target,
    columns,
    ...(locks.length > 0 ? { protectedRanges: locks } : {}),
    ...(rules.length > 0 ? { validationRules: rules } : {}),
    ...(pivots.length > 0 ? { pivots } : {}),
  };
}

function new_sheet(
  id: string,
  name: string,
  order: number,
  {
    columns,
    protectedRanges: locks,
    validationRules: rules,
    pivots,
  }: Pick<SheetSnapshot, "columns" | "protectedRanges" | "validationRules" | "pivots">,
): SheetSnapshot {
  return {
    id,
    name,
    order,
    rowCount: 1,
    cells: [],
    columns,
    ...(locks ? { protectedRanges: locks } : {}),
    ...(rules ? { validationRules: rules } : {}),
    ...(pivots ? { pivots } : {}),
  };
}
