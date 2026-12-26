import type {
  CellHyperlink,
  Column,
  ColumnFilter,
  DataValidationRule,
  SheetSnapshot,
  WorkbookTable,
} from "@sheetwrite/core";
import { sheetNameKey, workbookTableNameKey } from "@sheetwrite/core/codec";

import { areaA1 } from "./cell-reference.js";
import { columnWidthCharacters, columnWidthPixels } from "./format.js";
import { columnFilters, snapshotAutoFilter } from "./reader-autofilter.js";
import { columnFromParsed } from "./reader-columns.js";
import {
  claimSidecarSheets,
  uniqueSheetId,
  restoredDashboard,
  reconcileHyperlinks,
  type SheetwriteMetadata,
} from "./reader-sidecar.js";
import type { ParsedSheet } from "./reader-types.js";
import { readerFailure } from "./reader-values.js";
import { claimColumnKey, extendSheet } from "./reader-workbook.js";
import {
  assertResource,
  boundedErrorText,
  checkAbort,
  emitWarning,
  type XlsxCodecContext,
} from "./resources.js";
import { ParsedStyles } from "./styles.js";
import { conditionInFile } from "./validation-condition.js";

function snapshot_columns(
  source: ParsedSheet,
  meta: SheetSnapshot | undefined,
  formats_from_type: ReadonlySet<Column>,
  styles: ParsedStyles,
  context: XlsxCodecContext,
) {
  const table_column_count = source.tables.reduce(
    (maximum, table) => Math.max(maximum, table.range.end.col + 1),
    0,
  );
  const column_count = Math.max(
    1,
    source.columnCount,
    table_column_count,
    meta?.columns.length ?? 0,
  );
  assertResource(context, "maxColumnsPerSheet", column_count);
  const columns: Column[] = [];
  const keys = new Set<string>();
  // The saved keys first, as a new column further left would take one of them.
  const saved_keys = Array.from({ length: column_count }, (_, col) => {
    const saved = meta?.columns[col];
    return saved && claimColumnKey(saved.key, keys);
  });
  for (let col = 0; col < column_count; col++) {
    const meta_column = meta?.columns[col];
    const key = saved_keys[col] ?? claimColumnKey(`column${col + 1}`, keys);
    const native_column = columnFromParsed(source, styles, col, key);
    if (!meta_column) {
      columns.push(native_column);
      continue;
    }
    const column = structuredClone(meta_column);
    if (native_column.cellStyle) column.cellStyle = native_column.cellStyle;
    else delete column.cellStyle;
    const definition = source.columns.get(col);
    if (definition) {
      for (const property of ["width", "visible", "numberFormat"] as const) {
        const value = definition[property];
        // Preserve subpixel Sheetwrite widths only while the native column
        // still represents the metadata width; native edits remain authoritative.
        if (
          property === "width" &&
          value ===
            columnWidthPixels(
              columnWidthCharacters(meta_column.width, styles.digitWidth),
              styles.digitWidth,
            )
        )
          continue;
        if (value !== undefined) Object.assign(column, { [property]: structuredClone(value) });
      }
    }
    // 0.8 left a format from the type out of the file, so its cells say nothing about the column.
    if (!formats_from_type.has(meta_column)) {
      if (native_column.numberFormat) column.numberFormat = native_column.numberFormat;
      else delete column.numberFormat;
    }
    column.key = key;
    columns.push(column);
  }
  return columns;
}

/** Each rule of the file with the saved one it comes from: that of its area, else that of its place. */
function saved_rules_of(
  source: ParsedSheet,
  saved: readonly DataValidationRule[],
): (DataValidationRule | undefined)[] {
  const left = new Set(saved);
  const claims = source.validations.map(({ range }) => {
    const area = areaA1(range);
    const rule = [...left].find((candidate) => areaA1(candidate.range) === area);
    if (rule) left.delete(rule);
    return rule;
  });
  return claims.map((claim, index) => {
    const at_place = saved[index];
    if (claim || !at_place || !left.has(at_place)) return claim;
    if (conditionInFile(at_place.condition) === undefined) return undefined;

    left.delete(at_place);
    return at_place;
  });
}

function snapshot_validations(
  source: ParsedSheet,
  meta: SheetSnapshot | undefined,
  id: string,
  saved_by_others: boolean,
  context: XlsxCodecContext,
) {
  const saved = meta?.validationRules ?? [];
  const saved_rules = saved_rules_of(source, saved);
  const native_validations = source.validations.map((validation, index) => {
    const sidecar = saved_rules[index];
    const { range, allowBlank: allow_blank, ...fields } = validation;
    // A file has no word for a checkbox, or for a list that takes other values too.
    const in_file = sidecar && conditionInFile(sidecar.condition);
    if (in_file && JSON.stringify(in_file) === JSON.stringify(conditionInFile(fields.condition))) {
      fields.condition = sidecar.condition;
    }
    const same_blank_default =
      sidecar !== undefined &&
      allow_blank === (sidecar.allowBlank === undefined ? true : sidecar.allowBlank);
    return {
      id: sidecar?.id ?? `xlsx-validation-${index + 1}`,
      range: { sheet: id, ...structuredClone(range) },
      ...structuredClone(fields),
      ...(same_blank_default
        ? sidecar?.allowBlank !== undefined
          ? { allowBlank: sidecar.allowBlank }
          : {}
        : allow_blank !== undefined
          ? { allowBlank: allow_blank }
          : {}),
    };
  });
  // Such as a list that is too long for a file. One that Excel's user gave the area goes before it.
  const areas = new Set(source.validations.map(({ range }) => areaA1(range)));
  const only_saved = saved.filter(
    ({ condition, range }) => conditionInFile(condition) === undefined && !areas.has(areaA1(range)),
  );
  // Another program may have moved the cells, and nothing in the file says where to.
  if (saved_by_others && only_saved.length > 0) {
    const names = only_saved.map((rule) => `"${rule.id}" (${areaA1(rule.range)})`);
    emitWarning(context, {
      code: "validation-loss",
      message: boundedErrorText(
        `Left out validation rules that only Sheetwrite's own data has, because another program has saved the file since: ${names.join(", ")}`,
      ),
      sheet: source.name,
    });
    return native_validations;
  }

  return [
    ...native_validations,
    ...structuredClone(only_saved).map((rule) => ({
      ...rule,
      range: { ...rule.range, sheet: id },
    })),
  ];
}

function snapshot_hyperlinks(
  source: ParsedSheet,
  meta: SheetSnapshot | undefined,
  only_ours: SheetSnapshot | undefined,
  id: string,
  order: number,
  sheet_ids: ReadonlyMap<string, string>,
  context: XlsxCodecContext,
) {
  const native_hyperlinks = reconcileHyperlinks(
    source.hyperlinks.flatMap((link, link_index): CellHyperlink[] => {
      let target: CellHyperlink["target"] | null;
      if (link.target.kind !== "internal") {
        target = structuredClone(link.target);
      } else {
        const internal = link.target;
        const target_sheet = sheet_ids.get(sheetNameKey(internal.sheetName));
        if (!target_sheet) {
          emitWarning(context, {
            code: "hyperlink",
            message: "Hyperlink internal target references a missing worksheet and was dropped",
            sheet: source.name,
          });
          target = null;
        } else {
          target = {
            kind: "internal",
            range: { sheet: target_sheet, ...structuredClone(internal.range) },
          };
        }
      }
      if (!target) return [];
      return [
        {
          id: `xlsx-hyperlink-${order + 1}-${link_index + 1}`,
          ranges: [{ sheet: id, ...structuredClone(link.range) }],
          target,
          ...(link.display !== undefined ? { display: link.display } : {}),
        },
      ];
    }),
    meta?.hyperlinks,
  );
  const hyperlinks = source.hasHyperlinks
    ? native_hyperlinks
    : (structuredClone(only_ours?.hyperlinks) ?? []);
  return hyperlinks;
}

/**
 * The saved column of each column of the file's table: the one of its name. A renamed one is found by
 * the number that the file has for it. Sheetwrite writes 1, 2, 3, and Excel keeps the number when a
 * column moves. A program that numbers anew gives itself away by the columns whose names are left.
 *
 * Excel gives a new column the number after the highest one in the file, so it can get that of a
 * deleted last column. Only below a number that is still in use is a renamed column certain.
 */
function saved_table_columns(
  native_table: ParsedSheet["tables"][number],
  saved: WorkbookTable["columns"],
): (WorkbookTable["columns"][number] | undefined)[] {
  const by_name = new Map(
    saved.map(({ name }, place) => [workbookTableNameKey(name), place] as const),
  );
  const places = native_table.columns.map(({ name }) => by_name.get(workbookTableNameKey(name)));
  const has_number = (column: { readonly id: string }, place: number): boolean =>
    column.id === `${native_table.id}-column-${place + 1}`;
  const keeps_numbers = native_table.columns.every((column, index) => {
    const place = places[index];
    return place === undefined || has_number(column, place);
  });

  const taken = new Set(places);
  const last_in_use = Math.max(-1, ...places.filter((place) => place !== undefined));
  return native_table.columns.map((column, index) => {
    const place = places[index];
    if (place !== undefined) return saved[place];
    return keeps_numbers
      ? saved.find(
          (_, candidate) =>
            candidate < last_in_use && !taken.has(candidate) && has_number(column, candidate),
        )
      : undefined;
  });
}

/** `id`, or one like it that `used` doesn't have yet. */
function free_id(id: string, used: Set<string>): string {
  let free = id;
  for (let suffix = 2; used.has(free); suffix++) free = `${id}-${suffix}`;
  used.add(free);
  return free;
}

/**
 * The filter of each column of a table's AutoFilter, by its index in the
 * table. Sheetwrite's own metadata wins while the file's table keeps its range
 * and filtered columns, as it holds the exact conditions; otherwise the
 * file's are read, value lists against the table's data rows.
 */
function table_column_filters(
  native_table: ParsedSheet["tables"][number],
  meta_table: WorkbookTable | undefined,
  saved_columns: readonly (WorkbookTable["columns"][number] | undefined)[],
  values_in: ParsedSheet["valuesIn"],
  columns: readonly Column[],
  context: XlsxCodecContext,
): (ColumnFilter | undefined)[] {
  const { start, end } = native_table.range;
  const saved = saved_columns.map((column) => column?.filter);
  if (
    meta_table &&
    meta_table.range.start.row === start.row &&
    meta_table.range.start.col === start.col &&
    meta_table.range.end.row === end.row &&
    meta_table.range.end.col === end.col &&
    saved.filter((filter) => filter !== undefined).length === native_table.filterColumns.length &&
    native_table.filterColumns.every((column) => saved[column.col - start.col] !== undefined)
  ) {
    return structuredClone(saved);
  }

  const body = {
    start: start.row + (native_table.headerRow ? 1 : 0),
    end: end.row - (native_table.totalsRow ? 1 : 0),
  };
  const filters: (ColumnFilter | undefined)[] = [];
  for (const [col, filter] of columnFilters(
    native_table.filterColumns,
    body,
    values_in,
    columns,
    context,
  )) {
    filters[col - start.col] = filter;
  }
  return filters;
}

function snapshot_tables(
  source: ParsedSheet,
  meta: SheetSnapshot | undefined,
  id: string,
  saved_table_ids: Set<string>,
  used_table_ids: Set<string>,
  used_table_names: Set<string>,
  columns: readonly Column[],
  context: XlsxCodecContext,
) {
  const names_in_file = new Set(source.tables.map(({ name }) => workbookTableNameKey(name)));
  const tables: WorkbookTable[] = source.tables.map((native_table, table_index) => {
    const at_place = meta?.tables?.[table_index];
    const meta_table =
      meta?.tables?.find(
        (candidate) =>
          workbookTableNameKey(candidate.name) === workbookTableNameKey(native_table.name),
      ) ??
      (at_place && !names_in_file.has(workbookTableNameKey(at_place.name)) ? at_place : undefined);
    const saved_columns = saved_table_columns(native_table, meta_table?.columns ?? []);
    // A deleted column keeps its ID to itself: what was saved about it must not find a new one.
    const used_column_ids = new Set(meta_table?.columns.map((column) => column.id));
    const table_id = meta_table?.id ?? free_id(native_table.id, saved_table_ids);
    const table_name_key = workbookTableNameKey(native_table.name);
    if (used_table_ids.has(table_id) || used_table_names.has(table_name_key)) {
      return readerFailure(`workbook table ${native_table.name} has a duplicate identity or name`);
    }
    used_table_ids.add(table_id);
    used_table_names.add(table_name_key);
    const filters = table_column_filters(
      native_table,
      meta_table,
      saved_columns,
      source.valuesIn,
      columns,
      context,
    );
    const { filterColumns: _parsed_filters, ...table } = native_table;
    return {
      ...structuredClone(table),
      id: table_id,
      range: { sheet: id, ...structuredClone(native_table.range) },
      columns: native_table.columns.map((column, column_index) => {
        const filter = filters[column_index];
        return {
          ...structuredClone(column),
          id: saved_columns[column_index]?.id ?? free_id(column.id, used_column_ids),
          ...(filter ? { filter } : {}),
        };
      }),
      ...(meta_table?.style !== undefined ? { style: structuredClone(meta_table.style) } : {}),
      ...(meta_table?.unsupportedFeatures !== undefined
        ? { unsupportedFeatures: structuredClone(meta_table.unsupportedFeatures) }
        : {}),
    };
  });
  return tables;
}

/** The locks of `sheets` in words, such as `Orders: Sums (B2:B3)`. */
function locks_of(sheets: readonly SheetSnapshot[]): string[] {
  return sheets.flatMap(({ name, protectedRanges: ranges }) =>
    (ranges ?? []).map(
      (lock) => `${name}: ${lock.label ?? lock.id} (${lock.ranges.map(areaA1).join(", ")})`,
    ),
  );
}

/**
 * Names the locks after another program has saved the file. Without marks they come back on the cells
 * they had, which may have moved. Those of a saved sheet that no sheet of the file is any more are gone: it may
 * be deleted, or renamed and moved.
 */
function warn_of_locks(
  sheets: readonly SheetSnapshot[],
  saved: readonly SheetSnapshot[],
  is_placed: boolean,
  context: XlsxCodecContext,
): void {
  const kept = is_placed ? [] : locks_of(sheets);
  if (kept.length > 0) {
    emitWarning(context, {
      code: "invalid-metadata",
      message: boundedErrorText(
        `Another program has saved the file since, and may have moved cells. Check that these areas are still the ones to protect: ${kept.join("; ")}`,
      ),
      lost: boundedErrorText(`Protection may be on other cells now: ${kept.join("; ")}`),
    });
  }

  const found = new Set(sheets.map(({ id }) => id));
  const gone = locks_of(saved.filter(({ id }) => !found.has(id)));
  if (gone.length > 0) {
    emitWarning(context, {
      code: "invalid-metadata",
      message: boundedErrorText(
        `These areas are no longer protected, because the file has no sheet of that name any more: ${gone.join("; ")}`,
      ),
      lost: boundedErrorText(`Protection: ${gone.join("; ")}`),
    });
  }
}

export function buildWorkbookSheets(
  sourceSheets: readonly ParsedSheet[],
  {
    snapshot: metadata,
    formatsFromType: formats_from_type,
    savedByOthers: saved_by_others,
  }: SheetwriteMetadata,
  /** The saved data is where its cells are now, also if another program has moved them. */
  is_placed: boolean,
  styles: ParsedStyles,
  context: XlsxCodecContext,
) {
  const sheet_ids = new Map<string, string>();
  const resolved_metadata = claimSidecarSheets(sourceSheets, metadata, context);
  // Also those of saved sheets that are gone: a new sheet with such an ID would pass for that one.
  const used_ids = new Set(metadata?.sheets.map(({ id }) => id));

  const identities = sourceSheets.map((source, order) => {
    const meta = resolved_metadata[order];
    const id = meta?.id ?? uniqueSheetId(source.name, order, used_ids);
    sheet_ids.set(sheetNameKey(source.name), id);
    return { source, meta, id, order };
  });
  const saved_table_ids = new Set(
    metadata?.sheets.flatMap(({ tables }) => (tables ?? []).map((table) => table.id)),
  );
  const used_table_ids = new Set<string>();
  const used_table_names = new Set<string>();
  const sheets: SheetSnapshot[] = [];
  const columns_with_format_from_type = new Set<Column>();
  for (const { source, meta, id, order } of identities) {
    checkAbort(context);
    // A dashboard comes back from Sheetwrite metadata; its worksheet only holds static values.
    if (meta?.kind === "dashboard") {
      sheets.push(restoredDashboard(meta, id, source.name, order, source.state));
      continue;
    }
    // A file has a place for notes, links, conditional formats and row groups. Without any, after
    // another program's save, somebody has deleted them.
    const only_ours = saved_by_others ? undefined : meta;
    const columns = snapshot_columns(source, meta, formats_from_type, styles, context);
    for (const [col, column] of columns.entries()) {
      const saved = meta?.columns[col];
      if (saved && formats_from_type.has(saved) && column.numberFormat === saved.numberFormat) {
        columns_with_format_from_type.add(column);
      }
    }
    const row_count = Math.max(
      source.rowCount,
      source.tables.reduce((maximum, table) => Math.max(maximum, table.range.end.row + 1), 0),
    );
    assertResource(context, "maxRowsPerSheet", row_count);
    const has_old_places = saved_by_others && !is_placed;
    const validations = snapshot_validations(source, meta, id, has_old_places, context);
    const native_notes = source.notes.map((note) => ({
      addr: { sheet: id, row: note.row, col: note.col },
      text: note.text,
      ...(note.visible ? { visible: true } : {}),
    }));
    const notes = source.hasComments ? native_notes : (structuredClone(only_ours?.notes) ?? []);
    const hyperlinks = snapshot_hyperlinks(source, meta, only_ours, id, order, sheet_ids, context);
    const native_conditional_formats = source.conditionalFormats.map((rule) => ({
      ...structuredClone(rule),
      range: { ...structuredClone(rule.range), sheet: id },
      ...(rule.ranges
        ? { ranges: rule.ranges.map((range) => ({ ...structuredClone(range), sheet: id })) }
        : {}),
    }));
    const conditional_formats = source.hasConditionalFormatting
      ? native_conditional_formats
      : (structuredClone(only_ours?.conditionalFormats) ?? []);
    // A live view sort comes only from Sheetwrite's own metadata. The
    // worksheet sortState is kept unapplied, unless it is the export of that
    // view sort.
    const sort_keys = structuredClone(meta?.sortKeys) ?? [];
    const sort_state = sort_keys.length === 0 ? source.sortState : undefined;
    const tables = snapshot_tables(
      source,
      meta,
      id,
      saved_table_ids,
      used_table_ids,
      used_table_names,
      columns,
      context,
    );
    if (source.hasUnsupportedValidation && validations.length === 0) {
      emitWarning(context, {
        code: "validation-loss",
        message: "Excel data validation rules could not be mapped safely and were dropped",
        sheet: source.name,
      });
    }
    if (source.hasProtection) {
      emitWarning(context, {
        code: "unsupported-feature",
        message:
          "Excel locked-cell protection is static workbook security and cannot be mapped to Sheetwrite host authorization callbacks; it was not represented as protected ranges",
        sheet: source.name,
      });
    }
    sheets.push({
      id,
      name: source.name,
      order,
      ...(source.state === "hidden" || source.state === "veryHidden"
        ? { visibility: source.state }
        : {}),
      ...(source.tabColor ? { tabColor: source.tabColor } : {}),
      rowCount: row_count,
      columns,
      ...(source.frozenRows ? { frozenRows: source.frozenRows } : {}),
      ...(source.frozenCols ? { frozenCols: source.frozenCols } : {}),
      ...(source.activeCell ? { activeCell: source.activeCell } : {}),
      ...(source.zoom !== undefined ? { zoom: source.zoom } : {}),
      ...(source.rightToLeft ? { rightToLeft: true } : {}),
      ...(source.split ? { split: source.split } : {}),
      ...(source.rowMeta.length > 0 ? { rowMeta: source.rowMeta } : {}),
      ...(source.merges.length > 0 ? { merges: source.merges } : {}),
      ...(conditional_formats.length > 0 ? { conditionalFormats: conditional_formats } : {}),
      ...(hyperlinks.length > 0 ? { hyperlinks } : {}),
      ...(source.hasRowOutlines
        ? { rowGroups: source.rowGroups }
        : only_ours?.rowGroups
          ? { rowGroups: structuredClone(only_ours.rowGroups) }
          : {}),
      ...(validations.length > 0 ? { validationRules: validations } : {}),
      ...(meta?.protectedRanges ? { protectedRanges: structuredClone(meta.protectedRanges) } : {}),
      ...(source.spillHolders.length > 0 ? { spillHolders: [...source.spillHolders] } : {}),
      ...(notes.length > 0 ? { notes } : {}),
      ...(sort_keys.length > 0 ? { sortKeys: sort_keys } : {}),
      ...(sort_state ? { sortState: structuredClone(sort_state) } : {}),
      ...snapshotAutoFilter(
        source.autoFilter,
        meta,
        id,
        source.valuesIn,
        columns,
        row_count,
        context,
      ),
      ...(tables.length > 0 ? { tables } : {}),
      cells: [],
    });
  }
  if (saved_by_others) warn_of_locks(sheets, metadata?.sheets ?? [], is_placed, context);
  for (const owner of sheets) {
    // The file doesn't count the rows of what only the metadata has.
    const saved_areas = [
      ...(owner.validationRules ?? []).map(({ range }) => range),
      ...(owner.protectedRanges ?? []).flatMap(({ ranges }) => ranges),
    ];
    for (const { end } of saved_areas) extendSheet(owner, end.row, end.col);
    for (const hyperlink of owner.hyperlinks ?? []) {
      if (hyperlink.target.kind !== "internal") continue;
      const target_range = hyperlink.target.range;
      const target = sheets.find((candidate) => candidate.id === target_range.sheet);
      if (target) extendSheet(target, target_range.end.row, target_range.end.col);
    }
  }
  return {
    sheets,
    sheetIds: sheet_ids,
    resolvedMetadata: resolved_metadata,
    formatsFromType: columns_with_format_from_type,
  };
}
