/** What a sort of rows, a `permuteRows` operation, does to the tables on its sheet. */
import { colToA1, rangeA1 } from "../a1.js";
import type { Range } from "../types/coordinates.js";
import type { DocumentOp, SortKey } from "../types/document.js";
import type { WorkbookTable, WorkbookTableXmlElement } from "../types/table.js";

/**
 * Whether the range may move rows of the tables on its sheet. A sort in a
 * table sorts its whole body: all table columns, without the header and
 * totals rows. A range that crosses a table edge cannot sort (Microsoft
 * Support, "Sort data in a range or table in Excel": "You cannot sort this
 * way in a table").
 */
export function tablesAllowRowMove(tables: readonly WorkbookTable[], bounds: Range): boolean {
  return tables.every((table) => {
    const { range } = table;
    const body_start = range.start.row + (table.headerRow ? 1 : 0);
    const body_end = range.end.row - (table.totalsRow ? 1 : 0);
    const crosses =
      range.sheet === bounds.sheet &&
      range.start.row <= bounds.end.row &&
      range.end.row >= bounds.start.row &&
      range.start.col <= bounds.end.col &&
      range.end.col >= bounds.start.col;
    if (!crosses) return true;

    return (
      bounds.start.row === body_start &&
      bounds.end.row === body_end &&
      bounds.start.col === range.start.col &&
      bounds.end.col === range.end.col
    );
  });
}

/** Excel's message when merged cells of different sizes block a sort. */
export const MERGED_CELLS_SORT_MESSAGE =
  "To do this, all the merged cells need to be the same size.";

/** How a sort request changes a range. */
export type SortRangePlan =
  | { kind: "move"; operations: DocumentOp[] }
  | { kind: "unchanged" }
  | { kind: "refused"; message: string };

/** The table whose body (the rows between its header and totals rows) is `range`. */
export function tableWithBody(
  tables: readonly WorkbookTable[],
  range: Range,
): WorkbookTable | undefined {
  return tables.find((table) => {
    const body_start = table.range.start.row + (table.headerRow ? 1 : 0);
    const body_end = table.range.end.row - (table.totalsRow ? 1 : 0);
    return (
      table.range.sheet === range.sheet &&
      range.start.row === body_start &&
      range.end.row === body_end &&
      range.start.col === table.range.start.col &&
      range.end.col === table.range.end.col
    );
  });
}

/**
 * The `sortState` element Excel writes on a table after a sort: the sorted
 * body and one condition per key column. Export anchors its references to
 * the table's current range.
 */
export function tableSortState(body: Range, keys: readonly SortKey[]): WorkbookTableXmlElement {
  const first_row = body.start.row + 1;
  const last_row = body.end.row + 1;
  return {
    name: "sortState",
    attributes: { ref: rangeA1(body.start, body.end) },
    text: "",
    children: keys.map((key) => ({
      name: "sortCondition",
      attributes: {
        ref: `${colToA1(key.col)}${first_row}:${colToA1(key.col)}${last_row}`,
        ...(key.ascending ? {} : { descending: "1" }),
        ...(key.customList ? { customList: key.customList.join(",") } : {}),
      },
      text: "",
      children: [],
    })),
  };
}
