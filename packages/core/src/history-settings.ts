// Row settings, sheet settings, rules and range names of a stored step, after someone else inserted,
// deleted or moved rows or columns. They go through `followLines`, as those of the workbook did, so
// undo writes them where they are by now.

import { type AxisChange, indexAfterChange } from "./axis-resize.js";
import { formulaEdit } from "./history-formulas.js";
import { followLines, type LineEdit } from "./store/line-items.js";
import type { DocumentOp, Sheet, Workbook } from "./types/document.js";

export type SettingOperation = Extract<
  DocumentOp,
  { op: "setRowMeta" | "setSheetMeta" | "setValidationRule" | "setNamedRange" }
>;

type SheetMetaOperation = Extract<DocumentOp, { op: "setSheetMeta" }>;

function line_edit(change: AxisChange): LineEdit {
  return {
    sheet: change.sheet,
    axis: change.axis === "row" ? "row" : "column",
    remap: indexAfterChange(change),
    formulas: formulaEdit(change),
  };
}

/** A workbook with only the edited sheet, which holds `settings`, after the edit. */
function followed(settings: Partial<Sheet>, edit: LineEdit, names?: Workbook["namedRanges"]) {
  const sheet: Sheet = { id: edit.sheet, name: "", rowCount: 0, columns: [], ...settings };
  const workbook: Workbook = { sheets: [sheet], activeSheet: sheet.id };
  if (names) workbook.namedRanges = names;

  followLines(workbook, edit);
  return { sheet, names: workbook.namedRanges };
}

/** Entries of a list by column, on the columns where they are after the edit. */
function on_moved_columns<T>(
  entries: readonly T[],
  { axis, remap }: LineEdit,
  column: (entry: T) => number,
  with_column: (entry: T, col: number) => T,
): T[] {
  if (axis === "row") return [...entries];

  return entries.flatMap((entry) => {
    const col = remap(column(entry));
    return col === null ? [] : [with_column(entry, col)];
  });
}

function sheet_meta_after(operation: SheetMetaOperation, edit: LineEdit): DocumentOp | null {
  const patch = { ...operation.patch };
  const { autoFilter: auto_filter, conditionalFormats: formats, rowGroups: groups } = patch;
  const { sheet } = followed(
    {
      ...(patch.frozenRows === undefined ? {} : { frozenRows: patch.frozenRows }),
      ...(patch.frozenCols === undefined ? {} : { frozenCols: patch.frozenCols }),
      ...(auto_filter ? { autoFilter: auto_filter } : {}),
      ...(formats ? { conditionalFormats: [...formats] } : {}),
      ...(groups ? { rowGroups: [...groups] } : {}),
    },
    edit,
  );

  if (sheet.frozenRows !== undefined) patch.frozenRows = sheet.frozenRows;
  if (sheet.frozenCols !== undefined) patch.frozenCols = sheet.frozenCols;
  if (sheet.conditionalFormats) patch.conditionalFormats = sheet.conditionalFormats;
  if (sheet.rowGroups) patch.rowGroups = sheet.rowGroups;

  if (patch.filters) {
    patch.filters = on_moved_columns(
      patch.filters,
      edit,
      ([col]) => col,
      ([, filter], col) => [col, filter],
    );
  }
  if (patch.sortKeys) {
    patch.sortKeys = on_moved_columns(
      patch.sortKeys,
      edit,
      ({ col }) => col,
      (key, col) => ({ ...key, col }),
    );
  }

  if (auto_filter) {
    if (sheet.autoFilter) {
      patch.autoFilter = sheet.autoFilter;
    } else {
      // Its header row is gone. The workbook drops only the filter's range then, too.
      patch.autoFilter = null;
    }
  }

  return Object.keys(patch).length > 0 ? { ...operation, patch } : null;
}

/** `operation` where its settings lie after `change`; null when their rows or columns are gone. */
export function settingsAfterEdit(
  operation: SettingOperation,
  change: AxisChange,
): DocumentOp | null {
  const edit = line_edit(change);

  switch (operation.op) {
    case "setRowMeta": {
      if (operation.sheet !== edit.sheet || edit.axis !== "row") return operation;
      const row = edit.remap(operation.row);
      return row === null ? null : { ...operation, row };
    }

    case "setSheetMeta":
      return operation.sheet === edit.sheet ? sheet_meta_after(operation, edit) : operation;

    case "setValidationRule": {
      const [rule] = followed({ validationRules: [operation.rule] }, edit).sheet.validationRules!;
      // Without its cells the rule goes, also where the step moved it to other ones.
      return rule
        ? { ...operation, rule }
        : { op: "removeValidationRule", sheet: operation.sheet, id: operation.rule.id };
    }

    case "setNamedRange": {
      const { namedRange: named } = operation;
      // `history-formulas.ts` follows the formula of a name.
      if (named.range === undefined) return operation;
      const [name] = followed({}, edit, [named]).names!;
      return { ...operation, namedRange: name! };
    }
  }
}
