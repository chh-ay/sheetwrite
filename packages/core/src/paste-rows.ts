// Which rows of a sheet a pasted block takes.

/**
 * The rows a pasted block takes: consecutive sheet rows (`sheet`), the
 * view's rows (`view`), or the rows neither a filter nor Hide Rows hides
 * (`shown`).
 */
export type PasteRows = "sheet" | "view" | "shown";

/** The view that a block is pasted into. */
export interface PasteView {
  readonly toDataRow: (viewRow: number) => number;
  readonly toViewRow: (dataRow: number) => number | null;
  readonly rowCount: number;
  /** The data rows hidden by hand. */
  readonly hiddenRows: ReadonlySet<number>;
}

/**
 * The first `count` rows from view row `first` that neither a filter nor Hide
 * Rows hides, as data rows and view rows.
 */
export function shownRowsFrom(
  view: PasteView,
  first: number,
  count: number,
): { readonly data: readonly number[]; readonly view: readonly number[] } {
  const data_rows: number[] = [];
  const view_rows: number[] = [];
  for (let row = first; row < view.rowCount && data_rows.length < count; row++) {
    const data_row = view.toDataRow(row);
    if (view.hiddenRows.has(data_row)) continue;
    data_rows.push(data_row);
    view_rows.push(row);
  }
  return { data: data_rows, view: view_rows };
}

/** Where the rows of a block land; `row` counts from the block's first. */
export interface BlockRows {
  readonly dataRowAt: (row: number) => number;
  /** `null` for a sheet row that a filter hides. */
  readonly viewRowAt: (row: number) => number | null;
  /** How many rows the view has for the block. Sheet rows don't end with it: the sheet grows. */
  readonly room: number;
}

function row_in(list: readonly number[], index: number): number {
  const row = list[index];
  if (row === undefined) throw new Error(`Paste has no shown row ${index}`);
  return row;
}

/** Places a block of `height` rows from view row `first` on. */
export function blockRows(
  rows: PasteRows,
  view: PasteView,
  first: number,
  height: number,
): BlockRows {
  switch (rows) {
    case "sheet": {
      const first_data_row = view.toDataRow(first);
      return {
        dataRowAt: (row) => first_data_row + row,
        viewRowAt: (row) => view.toViewRow(first_data_row + row),
        room: Infinity,
      };
    }
    case "shown": {
      const shown = shownRowsFrom(view, first, height);
      return {
        dataRowAt: (row) => row_in(shown.data, row),
        viewRowAt: (row) => row_in(shown.view, row),
        room: shown.data.length,
      };
    }
    case "view":
      return {
        dataRowAt: (row) => view.toDataRow(first + row),
        viewRowAt: (row) => first + row,
        room: view.rowCount - first,
      };
  }
}
