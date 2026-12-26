import {
  type CellAddress,
  type CellScalar,
  createGrid,
  type DocumentOp,
  type Grid,
  type Theme,
  type WorkbookSnapshot,
} from "@sheetwrite/core";

import { type PageServer, SharedSheet } from "../showcases/shared-sheet.js";
import { followInBar, QUIET, standAt } from "./page-sheet.js";
import { type CellEdit, contentOf, type PersonKey, SHEET } from "./people-plan.js";

export interface PersonOptions {
  readonly key: PersonKey;
  readonly host: HTMLElement;
  readonly server: PageServer;
  readonly top: number;
  /** The cell that is chosen at the start. */
  readonly start: CellAddress;
  columnWidth(): number;
  theme(): Partial<Theme>;
  /** The connection or what waits for it has changed. */
  onState(): void;
  /** This person wrote into a cell; `shown` is what it shows now. */
  onOwnEdit(edit: CellEdit, shown: CellScalar): void;
  /** The sheet's cells have changed, or the grid is a new one. */
  onChange(grid: Grid): void;
}

/** One person's window on the home page: their sheet stands in the page's own rows and columns. */
export class Person {
  private constructor(
    private readonly options: PersonOptions,
    readonly sheet: SharedSheet,
  ) {}

  static async open(options: PersonOptions): Promise<Person> {
    const { key, server, start } = options;
    const sheet = await SharedSheet.open({
      server,
      author: key,
      openGrid: (document_now, chosen) => open_window(options, document_now, chosen ?? start),
      onState: () => options.onState(),
    });
    return new Person(options, sheet);
  }

  /** Nothing while the plan is loaded again. */
  get grid(): Grid | undefined {
    return this.sheet.grid;
  }

  /** The columns fill this person's own window; nobody else gets those widths. */
  fitColumns(): void {
    const { grid } = this;
    if (grid === undefined) return;
    const width = this.options.columnWidth();
    const columns = grid.store.getWorkbook().sheets[0]?.columns ?? [];
    const operations = columns.flatMap((column, col): DocumentOp[] =>
      column.width === width ? [] : [{ op: "setColumn", sheet: SHEET, col, patch: { width } }],
    );
    if (operations.length > 0) grid.applyRemoteOperations(operations);
    this.followTheme();
  }

  followTheme(): void {
    this.grid?.replaceTheme(this.options.theme());
  }
}

async function open_window(
  options: PersonOptions,
  document_now: WorkbookSnapshot,
  chosen: CellAddress,
): Promise<Grid> {
  const { host, top } = options;
  const snapshot = structuredClone(document_now);
  const width = options.columnWidth();
  for (const sheet of snapshot.sheets) {
    sheet.columns = sheet.columns.map((column) => ({ ...column, width }));
  }
  const grid = await createGrid(host, { snapshot, theme: options.theme(), config: QUIET });
  standAt(host, top);
  followInBar(grid, host);
  grid.setSelection({ kind: "cell", addr: chosen });
  grid.on("change", ({ source, changes }) => {
    if (source !== "remote") {
      for (const { addr, newValue: value } of changes) {
        const edit = { row: addr.row - top, col: addr.col, content: contentOf(value) };
        options.onOwnEdit(edit, grid.store.getCell(addr).resolved);
      }
    }
    options.onChange(grid);
  });
  options.onChange(grid);
  return grid;
}
