// Hands the cells that the engine read from a file to a store's sheets, which hold nothing yet.

import type { CellStore, CsvSheet } from "@sheetwrite/wasm";

import { colToA1 } from "../a1.js";
import type { StyleDictionary } from "../style-dictionary.js";
import type { Column } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { SnapshotCells } from "../xlsx-cells.js";
import { insertRemap } from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";
import type { StoreViewState } from "./view-state.js";

export function fillFromXlsx(
  { cells, sheets, styles, onProblem: on_problem }: SnapshotCells,
  store: CellStore,
  registry: SheetRegistry,
  dictionary: StyleDictionary,
  view: StoreViewState,
): void {
  const handles = sheets.map((sheet) =>
    sheet === undefined ? undefined : registry.handleOf(sheet),
  );
  const style_ids = Uint32Array.from(styles, (style) =>
    style === undefined ? 0 : dictionary.intern(style),
  );

  for (const problem of cells.fill(store, handles, style_ids)) on_problem(problem);
  for (const sheet of sheets) {
    if (sheet !== undefined) grow_for_spills(store, registry, view, sheet);
  }
}

/** Takes over the size of a sheet that the engine made larger for a spill. */
function grow_for_spills(
  store: CellStore,
  registry: SheetRegistry,
  view: StoreViewState,
  sheet: SheetId,
): void {
  const meta = registry.sheetMeta(sheet);
  const spills = store.spillRanges(registry.handleOf(sheet));
  let row_count = meta.rowCount;
  let column_count = meta.columns.length;
  for (let at = 0; at < spills.length; at += 4) {
    row_count = Math.max(row_count, (spills[at + 2] ?? 0) + 1);
    column_count = Math.max(column_count, (spills[at + 3] ?? 0) + 1);
  }

  const added_rows = row_count - meta.rowCount;
  if (added_rows > 0) {
    const edit = { kind: "insert", at: meta.rowCount, count: added_rows } as const;
    meta.rowCount = row_count;
    view.rowsChanged(sheet, edit);
  }

  const old_count = meta.columns.length;
  if (column_count > old_count) {
    meta.columns.push(...new_columns(meta.columns, column_count));
    view.columnsChanged(sheet, insertRemap(old_count, column_count - old_count));
  }
}

function new_columns(columns: readonly Column[], count: number): Column[] {
  const keys = new Set(columns.map(({ key }) => key));
  return Array.from({ length: count - columns.length }, (_, offset) => {
    const index = columns.length + offset;
    const stem = `column${index + 1}`;
    let key = stem;
    for (let suffix = 2; keys.has(key); suffix++) key = `${stem}_${suffix}`;

    keys.add(key);
    return { key, header: colToA1(index), width: 75, type: "general" };
  });
}

/** The sheet with `handle` has at least the size of the file. */
export function fillFromCsv(
  file: CsvSheet,
  store: CellStore,
  handle: number,
  dictionary: StyleDictionary,
): void {
  const used = file.usedFormats();
  const styles = Uint32Array.from(file.formats(), (code, place) =>
    (used & (1 << place)) !== 0 && code !== "" ? dictionary.intern({ numberFormat: code }) : 0,
  );

  store.beginPageLoad();
  file.attach(store, handle, styles);
}
