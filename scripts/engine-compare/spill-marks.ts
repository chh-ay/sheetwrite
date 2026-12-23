import { SheetObjects } from "../../packages/core/src/store/sheet-objects.js";
import { SheetRegistry } from "../../packages/core/src/store/sheet-registry.js";
import { spillHolderOperations } from "../../packages/core/src/store/spill-holders.js";
import type { Sheet } from "../../packages/core/src/types/document.js";
import type { CellStore } from "../../packages/wasm/loader.js";
import { cellAddress } from "./observe.js";

/** The marked cells of each sheet, by the sheet's id. */
export type MarkedCells = ReadonlyMap<string, readonly string[]>;

/**
 * The marks that say which of two overlapping spills holds the cells. The
 * engine knows which marks an edit needs, and core sets them; this sets them
 * with core's own code, for a store that is used without core. A build from
 * before the marks has none, and nothing happens.
 */
export class SpillMarks {
  private readonly registry = new SheetRegistry({ sheets: [], activeSheet: "" });
  private readonly objects: SheetObjects;

  constructor(private readonly store: () => CellStore) {
    this.objects = new SheetObjects(store, this.registry);
  }

  /** Makes a sheet known; it needs its name in the store first. */
  track(sheet: string, handle: number): void {
    // The marks need nothing of a sheet but its id.
    if (!this.registry.find(sheet)) this.registry.insertSheet({ id: sheet } as Sheet, 0);
    this.registry.bind(sheet, handle);
  }

  /** Sets and removes the marks that the last commit of a person's own edit asks for. */
  keepHolders(): void {
    const store = this.store();
    if (!("takeSpillHolderChanges" in store)) return;
    const missing = store.takeSpillHolderChanges();
    if (!missing) return;

    const sheet_of = (handle: number) => this.registry.idsByHandle[handle];
    for (const { sheet, cells } of spillHolderOperations(missing, sheet_of)) {
      this.objects.setSpillHolders(sheet, cells);
    }
  }

  read(handles: Iterable<number>): MarkedCells {
    const store = this.store();
    const marked = new Map<string, string[]>();
    if (!("takeSpillHolderChanges" in store)) return marked;

    for (const handle of handles) {
      const sheet = this.registry.idsByHandle[handle];
      const list = store.sheetObjects(handle, "spillHolder");
      if (sheet === undefined || list === undefined) continue;
      const holders: { cell: string }[] = JSON.parse(list);
      marked.set(
        sheet,
        holders.map(({ cell }) => cell),
      );
    }

    return marked;
  }

  /** Gives the sheets the marks they had, as an undo or opening a file does. */
  restore(handles: Iterable<number>, wanted: MarkedCells): void {
    for (const [sheet, now] of this.read(handles)) {
      const before = wanted.get(sheet) ?? [];
      const change = (cell: string, holds: boolean) => {
        const [row, col] = cellAddress(cell);
        return { row, col, holds };
      };

      this.objects.setSpillHolders(sheet, [
        ...now.filter((cell) => !before.includes(cell)).map((cell) => change(cell, false)),
        ...before.filter((cell) => !now.includes(cell)).map((cell) => change(cell, true)),
      ]);
    }
  }
}
