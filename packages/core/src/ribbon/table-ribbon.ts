// The table commands of the ribbon: Home › Styles › Format as Table and the
// contextual Table Design tab. The grid runs `table-commands.ts` and draws the
// styles (`tableCommandsOf`); the rest changes the table at the active cell
// through the public API.

import { h } from "../dom.js";
import { type GridTableCommands, tableCommandsOf } from "../grid-dialogs.js";
import { selectionCell } from "../selection.js";
import {
  EMPTY_TABLE_AUTO_FILTER,
  tableHiddenButtons,
  withTableFilterButtons,
} from "../store/autofilter.js";
import { rangeContains } from "../store/ranges.js";
import type { Grid } from "../types/grid.js";
import type { WorkbookTable, WorkbookTablePatch, WorkbookTableStyle } from "../types/table.js";
import { TABLE_STYLE_FAMILIES, validateWorkbookTableName } from "../workbook-table.js";
import type {
  RibbonCheckSpec,
  RibbonFieldSpec,
  RibbonGallerySpec,
  RibbonTabSpec,
} from "./command-spec.js";
/** The table that holds the active cell, or null. */
function focus_table(grid: Grid): WorkbookTable | null {
  const cell = selectionCell(grid.getSelection());
  if (cell === null) return null;
  const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === cell.sheet);
  return sheet?.tables?.find((candidate) => rangeContains(candidate.range, cell)) ?? null;
}

/** Change the table at the active cell as one undoable step. */
function update_focus_table(grid: Grid, patch: (table: WorkbookTable) => WorkbookTablePatch) {
  const table = focus_table(grid);
  if (table === null) return null;
  return grid.applyTransaction({
    patches: [
      { op: "updateTable", sheet: table.range.sheet, tableId: table.id, patch: patch(table) },
    ],
  });
}

/** The table's style with `change`; a table without one starts from Excel's options. */
function restyled(table: WorkbookTable, change: WorkbookTableStyle): WorkbookTablePatch {
  return { style: { showRowStripes: true, ...table.style, ...change } };
}

/** Thumbnail rows and columns, as small as still shows a style's header, bands and edges. */
const THUMBNAIL_ROWS = 5;
const THUMBNAIL_COLS = 4;

/**
 * A picture of the built-in table style `name`: five rows of four cells in
 * the grid's theme, coloured once the grid's table styles have loaded.
 */
function table_thumbnail(grid: Grid, name: string): HTMLElement {
  const picture = h("span", { className: "sheetwrite-table-thumbnail", "aria-hidden": "true" });
  const cells: HTMLElement[] = [];
  for (let index = 0; index < THUMBNAIL_ROWS * THUMBNAIL_COLS; index++) {
    const cell = h("span");
    cell.style.backgroundColor = grid.getTheme().bg;
    cells.push(picture.appendChild(cell));
  }
  void tableCommandsOf(grid)
    ?.regions()
    .then((region_of) => {
      const region = region_of({
        id: name,
        name,
        range: {
          sheet: "",
          start: { row: 0, col: 0 },
          end: { row: THUMBNAIL_ROWS - 1, col: THUMBNAIL_COLS - 1 },
        },
        columns: [],
        headerRow: true,
        totalsRow: false,
        style: { name, showRowStripes: true },
      });
      cells.forEach((cell, index) => {
        const style = region?.styleAt(Math.floor(index / THUMBNAIL_COLS), index % THUMBNAIL_COLS);
        if (style?.backgroundColor !== undefined)
          cell.style.backgroundColor = style.backgroundColor;
        for (const side of ["top", "right", "bottom", "left"] as const) {
          const line = style?.border?.[side];
          if (line?.color !== undefined)
            cell.style.setProperty(`border-${side}`, `1px solid ${line.color}`);
        }
      });
    });
  return picture;
}

/** Excel's gallery sections: Light, Medium and Dark, each style by Excel's name. */
const TABLE_STYLE_SECTIONS = TABLE_STYLE_FAMILIES.map(([family, count]) => ({
  label: family,
  items: Array.from({ length: count }, (_, index) => ({
    value: `TableStyle${family}${index + 1}`,
    label: `Table Style ${family} ${index + 1}`,
  })),
}));

/**
 * The style gallery of Home › Format as Table and Table Design › Table
 * Styles. On a table it changes the table's style; elsewhere it opens Create
 * Table and makes a table in the picked style, as Excel does.
 */
export const tableStyleGallery = (id: string, label: string): RibbonGallerySpec => ({
  kind: "gallery",
  id,
  label,
  icon: "formatAsTable",
  availability: "edit",
  sections: TABLE_STYLE_SECTIONS,
  thumbnail: table_thumbnail,
  selected: (grid) => focus_table(grid)?.style?.name ?? null,
  apply: (grid, style) => {
    if (focus_table(grid) === null) grid.actions.createTable({ style });
    else update_focus_table(grid, (table) => restyled(table, { name: style }));
  },
});

/** Excel's messages for a refused table name. */
const BAD_TABLE_NAME = "The name that you entered is not valid.";
const TAKEN_TABLE_NAME = "The name entered already exists. Enter a unique name.";

/** Table Design › Table Name: the name, changed as one step; formulas follow it. */
const table_name: RibbonFieldSpec = {
  kind: "field",
  id: "tableName",
  label: "Table Name",
  chars: 12,
  availability: "edit",
  read: (grid) => focus_table(grid)?.name ?? "",
  apply: (grid, value) => {
    const table = focus_table(grid);
    if (table === null) return null;
    const workbook = grid.store.getWorkbook();
    const taken = [...workbook.sheets.flatMap((sheet) => sheet.tables ?? [])]
      .filter((other) => other.id !== table.id)
      .map((other) => other.name)
      .concat((workbook.namedRanges ?? []).map((name) => name.name));
    const checked = validateWorkbookTableName(value.trim(), taken);
    if (!checked.ok) return checked.code === "duplicate" ? TAKEN_TABLE_NAME : BAD_TABLE_NAME;
    const result = update_focus_table(grid, () => ({ name: checked.name }));
    return result?.status === "rejected" ? BAD_TABLE_NAME : null;
  },
};

/** Run one of the grid's table commands on the table at the active cell. */
function run_table_command(
  grid: Grid,
  command: (commands: GridTableCommands, table: WorkbookTable) => void,
): void {
  const table = focus_table(grid);
  const commands = tableCommandsOf(grid);
  if (table !== null && commands !== undefined) command(commands, table);
}

/** A Table Style Options checkbox over one of the table's style flags. */
const style_option = (
  id: string,
  label: string,
  flag: keyof Omit<WorkbookTableStyle, "name">,
): RibbonCheckSpec => ({
  kind: "check",
  id,
  label,
  availability: "edit",
  read: (grid) => {
    const style = focus_table(grid)?.style;
    // A table without a style shows Excel's options: banded rows only.
    return flag === "showRowStripes" ? style?.showRowStripes !== false : style?.[flag] === true;
  },
  apply: (grid, checked) =>
    update_focus_table(grid, (table) => restyled(table, { [flag]: checked })),
});

/** Table Design › Header Row and Total Row: the table gains or loses the row. */
const row_option = (id: string, label: string, part: "header" | "total"): RibbonCheckSpec => ({
  kind: "check",
  id,
  label,
  availability: "edit",
  read: (grid) => {
    const table = focus_table(grid);
    return part === "header" ? table?.headerRow === true : table?.totalsRow === true;
  },
  apply: (grid, checked) =>
    run_table_command(grid, (commands, table) => commands.setRow(table, part, checked)),
});

/**
 * Table Design › Filter Button: whether the table's header row shows its
 * filter buttons. Off hides them and keeps the filters, so the rows they
 * hide stay hidden; on shows them again with the filters (verified in Excel
 * 16.0.20625). A table without an AutoFilter gets an empty one.
 */
const filter_button: RibbonCheckSpec = {
  kind: "check",
  id: "tableFilterButton",
  label: "Filter Button",
  availability: "edit",
  read: (grid) => {
    const table = focus_table(grid);
    return table?.autoFilter !== undefined && tableHiddenButtons(table).size === 0;
  },
  apply: (grid, checked) =>
    update_focus_table(grid, (table) => {
      if (table.autoFilter) {
        return {
          autoFilter: withTableFilterButtons(table.autoFilter, table.columns.length, checked),
        };
      }
      return { autoFilter: checked ? EMPTY_TABLE_AUTO_FILTER : null };
    }),
};

/**
 * Excel's contextual Table Design tab: it shows while the active cell is in
 * a table (see `contextual-tabs.ts`), named "Table" on a narrow ribbon.
 */
export const TABLE_DESIGN_TAB: RibbonTabSpec = {
  label: "Table Design",
  shortLabel: "Table",
  keyTip: "JT",
  contextual: (grid) => focus_table(grid) !== null,
  reduceOrder: ["tableStyles", "tableStyleOptions", "properties"],
  groups: [
    {
      id: "properties",
      label: "Properties",
      icon: "resizeTable",
      layout: "flow",
      controls: [
        table_name,
        {
          kind: "button",
          id: "resizeTable",
          label: "Resize Table",
          icon: "resizeTable",
          availability: "edit",
          run: (grid) => run_table_command(grid, (commands, table) => commands.resize(table)),
        },
      ],
    },
    {
      id: "tableStyleOptions",
      label: "Table Style Options",
      icon: "table",
      layout: "rows",
      rows: [
        [
          row_option("tableHeaderRow", "Header Row", "header"),
          style_option("tableFirstColumn", "First Column", "showFirstColumn"),
          filter_button,
        ],
        [
          row_option("tableTotalRow", "Total Row", "total"),
          style_option("tableLastColumn", "Last Column", "showLastColumn"),
        ],
        [
          style_option("tableBandedRows", "Banded Rows", "showRowStripes"),
          style_option("tableBandedColumns", "Banded Columns", "showColumnStripes"),
        ],
      ],
    },
    {
      id: "tableStyles",
      label: "Table Styles",
      icon: "formatAsTable",
      layout: "flow",
      controls: [tableStyleGallery("tableQuickStyles", "Quick Styles")],
    },
  ],
};
