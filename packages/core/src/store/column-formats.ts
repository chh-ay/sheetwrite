import type { CellStore } from "@sheetwrite/wasm";

import type { Column } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { SheetRegistry } from "./sheet-registry.js";
import type { StyleList } from "./style-list.js";
import { NOT_LISTED } from "./style-list.js";

/** Sheets whose columns the engine has to hear about, until its document owns them. */
export class ColumnFormats {
  readonly #changed = new Set<SheetId>();

  constructor(
    private readonly engine: () => Pick<CellStore, "changeColumns">,
    private readonly sheets: SheetRegistry,
    private readonly styles: StyleList,
  ) {}

  changed(sheet: SheetId): void {
    this.#changed.add(sheet);
  }

  flush(): void {
    for (const id of this.#changed) {
      const sheet = this.sheets.find(id);
      if (!sheet) continue;

      this.engine().changeColumns(
        this.sheets.handleOf(id),
        JSON.stringify(this.#runs(sheet.columns)),
      );
    }
    this.#changed.clear();
  }

  #runs(columns: readonly Column[]): object[] {
    const runs = [];
    let first = 0;
    for (const [index, column] of columns.entries()) {
      const next = columns[index + 1];
      const number = this.styles.ofColumn(column);
      const { numberLocale = null } = column;
      if (
        next &&
        this.styles.ofColumn(next) === number &&
        (next.numberLocale ?? null) === numberLocale
      )
        continue;

      const format = number === NOT_LISTED ? null : this.styles.get(number);
      runs.push({ firstIndex: first, lastIndex: index, settings: { format, numberLocale } });
      first = index + 1;
    }
    return runs;
  }
}
