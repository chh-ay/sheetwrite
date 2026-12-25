import { cellA1 } from "../../packages/core/src/a1.js";
import type {
  ObjectChange,
  SpillHolderObject,
} from "../../packages/core/src/store/object-changes.js";
import { spillHolderOperations } from "../../packages/core/src/store/spill-holders.js";
import type { SpillHolderChange } from "../../packages/core/src/types/document.js";
import type { CellStore } from "../../packages/wasm/loader.js";
import { cellAddress } from "./observe.js";

/** The marked cells of each sheet, by the sheet's id. */
export type MarkedCells = ReadonlyMap<string, readonly string[]>;

/**
 * The marks that say which of two overlapping spills holds the cells. The
 * engine knows which marks an edit needs, and core sets them; this sets them
 * for a store that is used without core. A build from before the marks has
 * none, and nothing happens.
 */
export class SpillMarks {
  private readonly sheets = new Map<number, string>();
  private last_id = 0;

  constructor(private readonly store: () => CellStore) {}

  /** Makes a sheet known; it needs its name in the store first. */
  track(sheet: string, handle: number): void {
    this.sheets.set(handle, sheet);
  }

  private holders(handle: number): SpillHolderObject[] {
    const list = this.store().sheetObjects(handle, "spillHolder");

    return list === undefined ? [] : (JSON.parse(list) as SpillHolderObject[]);
  }

  private set(handle: number, sheet_id: string, cells: readonly SpillHolderChange[]): void {
    const holders = this.holders(handle);
    const changes = cells.flatMap(({ row, col, holds }): ObjectChange[] => {
      const cell = cellA1(row, col);
      const there = holders.filter((holder) => holder.cell === cell);
      if (!holds) {
        return there.map(({ id }) => ({ type: "spillHolder", sheetId: sheet_id, remove: id }));
      }
      if (there.length > 0) return [];

      const id = (++this.last_id).toString().padStart(12, "0");

      return [{ type: "spillHolder", sheetId: sheet_id, put: { id, cell } }];
    });

    if (changes.length > 0) this.store().changeObjects(JSON.stringify(changes), false);
  }

  /** Sets and removes the marks that the last commit of a person's own edit asks for. */
  keepHolders(): void {
    const store = this.store();
    if (!("takeSpillHolderChanges" in store)) return;
    const missing = store.takeSpillHolderChanges();
    if (!missing) return;

    const handles = new Map([...this.sheets].map(([handle, sheet]) => [sheet, handle]));
    for (const { sheet, cells } of spillHolderOperations(missing, (at) => this.sheets.get(at))) {
      this.set(handles.get(sheet)!, sheet, cells);
    }
  }

  read(handles: Iterable<number>): MarkedCells {
    const store = this.store();
    const marked = new Map<string, string[]>();
    if (!("takeSpillHolderChanges" in store)) return marked;

    for (const handle of handles) {
      const sheet = this.sheets.get(handle);
      if (sheet === undefined) continue;

      marked.set(
        sheet,
        this.holders(handle).map(({ cell }) => cell),
      );
    }

    return marked;
  }

  /** Gives the sheets the marks they had, as an undo or opening a file does. */
  restore(handles: Iterable<number>, wanted: MarkedCells): void {
    const all = [...handles];
    const by_sheet = new Map(all.map((handle) => [this.sheets.get(handle), handle]));
    for (const [sheet, now] of this.read(all)) {
      const before = wanted.get(sheet) ?? [];
      const change = (cell: string, holds: boolean) => {
        const [row, col] = cellAddress(cell);
        return { row, col, holds };
      };

      this.set(by_sheet.get(sheet)!, sheet, [
        ...now.filter((cell) => !before.includes(cell)).map((cell) => change(cell, false)),
        ...before.filter((cell) => !now.includes(cell)).map((cell) => change(cell, true)),
      ]);
    }
  }
}
