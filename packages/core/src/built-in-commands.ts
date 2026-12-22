// The built-in commands by their public action name, the names a host's
// `contextMenu` items use. Each has one label, glyph and handler here, which
// the cell context menu, the ribbon's menus and a custom toolbar all show, so
// the surfaces cannot drift. A surface adds only its own placement, such as a
// ribbon KeyTip.

import type { IconName } from "./icons/icon-names.js";
import type { ContextMenuActionName, GridActions } from "./types/grid.js";

export interface BuiltInCommand {
  readonly label: string;
  /** Absent where Excel draws none, as on Pick From Drop-down List…. */
  readonly icon?: IconName;
  readonly run: (actions: GridActions) => unknown;
}

export type BuiltInCommandName = Exclude<ContextMenuActionName, "separator">;

export const BUILT_IN_COMMANDS: Readonly<Record<BuiltInCommandName, BuiltInCommand>> = {
  cut: { label: "Cut", icon: "cut", run: (actions) => actions.cut() },
  copy: { label: "Copy", icon: "copy", run: (actions) => actions.copy() },
  paste: { label: "Paste", icon: "paste", run: (actions) => actions.paste() },
  pasteValues: { label: "Values", icon: "pasteValues", run: (actions) => actions.pasteValues() },
  pasteFormulas: {
    label: "Formulas",
    icon: "pasteFormulas",
    run: (actions) => actions.pasteSpecial({ paste: "formulas" }),
  },
  pasteFormatting: {
    label: "Formatting",
    icon: "pasteFormatting",
    run: (actions) => actions.pasteSpecial({ paste: "formats" }),
  },
  pasteTranspose: {
    label: "Transpose",
    icon: "pasteTranspose",
    run: (actions) => actions.pasteSpecial({ transpose: true }),
  },
  pasteLink: {
    label: "Paste Link",
    icon: "pasteLink",
    run: (actions) => actions.pasteSpecial({ link: true }),
  },
  pasteVisibleRows: {
    label: "Paste into visible rows only",
    icon: "pasteVisibleRows",
    run: (actions) => actions.pasteVisibleRows(),
  },
  pasteSpecial: {
    label: "Paste Special…",
    icon: "pasteSpecial",
    run: (actions) => actions.pasteSpecial({ ask: true }),
  },
  clearContents: {
    label: "Clear Contents",
    icon: "clearContents",
    run: (actions) => actions.clearContents(),
  },
  merge: { label: "Merge Cells", icon: "merge", run: (actions) => actions.merge({ ask: true }) },
  unmerge: { label: "Unmerge Cells", icon: "unmerge", run: (actions) => actions.unmerge() },
  insertRowAbove: {
    label: "Insert Row Above",
    icon: "insert",
    run: (actions) => actions.insertRowAbove(),
  },
  insertRowBelow: {
    label: "Insert Row Below",
    icon: "insert",
    run: (actions) => actions.insertRowBelow(),
  },
  deleteRow: { label: "Delete Sheet Rows", icon: "delete", run: (actions) => actions.deleteRow() },
  moveRowUp: { label: "Move Rows Up", icon: "moveUp", run: (actions) => actions.moveRowUp() },
  moveRowDown: {
    label: "Move Rows Down",
    icon: "moveDown",
    run: (actions) => actions.moveRowDown(),
  },
  hideRow: { label: "Hide Rows", icon: "hideRows", run: (actions) => actions.hideRows() },
  showAllRows: { label: "Unhide Rows", icon: "unhideRows", run: (actions) => actions.showRows() },
  autoFitRow: {
    label: "AutoFit Row Height",
    icon: "autoFitRowHeight",
    run: (actions) => actions.autoFitRows(),
  },
  insertColumnLeft: {
    label: "Insert Column Left",
    icon: "insertColumns",
    run: (actions) => actions.insertColumnLeft(),
  },
  insertColumnRight: {
    label: "Insert Column Right",
    icon: "insertColumns",
    run: (actions) => actions.insertColumnRight(),
  },
  deleteColumn: {
    label: "Delete Sheet Columns",
    icon: "deleteColumns",
    run: (actions) => actions.deleteColumn(),
  },
  moveColumnLeft: {
    label: "Move Columns Left",
    icon: "moveLeft",
    run: (actions) => actions.moveColumnLeft(),
  },
  moveColumnRight: {
    label: "Move Columns Right",
    icon: "moveRight",
    run: (actions) => actions.moveColumnRight(),
  },
  hideColumn: {
    label: "Hide Columns",
    icon: "hideColumns",
    run: (actions) => actions.hideColumns(),
  },
  showAllColumns: {
    label: "Unhide Columns",
    icon: "unhideColumns",
    run: (actions) => actions.showColumns(),
  },
  autoFitColumn: {
    label: "AutoFit Column Width",
    icon: "autoFitColumnWidth",
    run: (actions) => actions.autoFitColumns(),
  },
  clearFilter: {
    label: "Clear Filter",
    icon: "clearFilter",
    run: (actions) => actions.clearFilter(),
  },
  filterBySelection: {
    label: "Filter by Selected Cell's Value",
    icon: "filter",
    run: (actions) => actions.filterBySelection(),
  },
  reapplyFilter: {
    label: "Reapply",
    icon: "reapplyFilter",
    run: (actions) => actions.reapplyFilter(),
  },
  sortAscending: { label: "Sort A to Z", icon: "sortAsc", run: (actions) => actions.sort(true) },
  sortDescending: { label: "Sort Z to A", icon: "sortDesc", run: (actions) => actions.sort(false) },
  sortViewAscending: {
    label: "Sort View A to Z",
    icon: "sortView",
    run: (actions) => actions.sortView(true),
  },
  sortViewDescending: {
    label: "Sort View Z to A",
    icon: "sortView",
    run: (actions) => actions.sortView(false),
  },
  downloadCsv: { label: "Export CSV", icon: "exportCsv", run: (actions) => actions.downloadCsv() },
  exportXlsx: { label: "Export XLSX", icon: "exportXlsx", run: (actions) => actions.exportXlsx() },
  editNote: { label: "Edit Note", icon: "note", run: (actions) => actions.editNote() },
  deleteNote: { label: "Delete Note", icon: "deleteNote", run: (actions) => actions.deleteNote() },
  showHideNote: {
    label: "Show/Hide Note",
    icon: "showHideNote",
    run: (actions) => actions.showHideNote(),
  },
  pivotFields: {
    label: "Show Field List",
    icon: "pivotTable",
    run: (actions) => actions.showPivotFields(),
  },
  insertCells: {
    label: "Insert Cells…",
    icon: "insertCells",
    run: (actions) => actions.insertCells({ ask: true }),
  },
  deleteCells: {
    label: "Delete Cells…",
    icon: "deleteCells",
    run: (actions) => actions.deleteCells({ ask: true }),
  },
  formatCells: {
    label: "Format Cells…",
    icon: "formatCells",
    run: (actions) => actions.formatCells(),
  },
  pickFromList: { label: "Pick From Drop-down List…", run: (actions) => actions.pickFromList() },
};
