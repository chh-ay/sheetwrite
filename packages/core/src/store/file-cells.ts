// Hands the cells that the engine read from a file to a store's sheets, which hold nothing yet.

import type { CellStore, CsvSheet } from "@sheetwrite/wasm";

import type { StyleDictionary } from "../style-dictionary.js";
import type { SnapshotCells } from "../xlsx-cells.js";
import type { SheetRegistry } from "./sheet-registry.js";

export function fillFromXlsx(
  { cells, sheets, styles, onProblem: on_problem }: SnapshotCells,
  store: CellStore,
  registry: SheetRegistry,
  dictionary: StyleDictionary,
): void {
  const handles = sheets.map((sheet) =>
    sheet === undefined ? undefined : registry.handleOf(sheet),
  );
  const style_ids = Uint32Array.from(styles, (style) =>
    style === undefined ? 0 : dictionary.intern(style),
  );

  for (const problem of cells.fill(store, handles, style_ids)) on_problem(problem);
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
