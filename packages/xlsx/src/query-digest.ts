import type {
  ExternalLink,
  SavedQuery,
  WorkbookSnapshot,
  XlsxSourceModelTable,
} from "@sheetwrite/core";

import { daxTable, withDaxTables } from "./model/dax-pieces.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";

// Stale-part checks run on every export, so they stay outside the lazily
// loaded Power Query module.
const FNV_OFFSET = 0x811c9dc5;
const FNV_PRIME = 0x01000193;
const SECOND_LANE_SEED = 0x9e3779b9;
const HEX_RADIX = 16;
const HEX_DIGITS_PER_LANE = 8;

function canonical(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonical);
  if (value === null || typeof value !== "object") return value;

  const output: Record<string, unknown> = {};
  for (const [key, entry] of Object.entries(value).sort(([left], [right]) =>
    left < right ? -1 : left > right ? 1 : 0,
  )) {
    if (entry !== undefined) output[key] = canonical(entry);
  }

  return output;
}

/** 64-bit hex fingerprint of text, with two FNV-1a lanes. */
export function textDigest(text: string): string {
  let low = FNV_OFFSET;
  let high = SECOND_LANE_SEED;
  for (let index = 0; index < text.length; index++) {
    const code = text.charCodeAt(index);
    low = Math.imul(low ^ code, FNV_PRIME) >>> 0;
    high = (Math.imul(high ^ code, FNV_PRIME) ^ (high >>> 15)) >>> 0;
  }

  return (
    high.toString(HEX_RADIX).padStart(HEX_DIGITS_PER_LANE, "0") +
    low.toString(HEX_RADIX).padStart(HEX_DIGITS_PER_LANE, "0")
  );
}

/** Fingerprint of `workbook.queries`; retained query parts are valid only while it matches. */
export function queriesDigest(queries: readonly SavedQuery[] | undefined): string {
  return textDigest(JSON.stringify(canonical(queries ?? [])));
}

/**
 * Digest of what a kept Excel data model part must match: the data model, the saved queries,
 * and the columns and summaries that the pivots over the model need from it. A renamed worksheet
 * table changes the formulas that name it, but not Excel's model, so they count with the names
 * at import, which `tables` has.
 */
export function modelDigest(
  snapshot: WorkbookSnapshot,
  tables: readonly XlsxSourceModelTable[],
): string {
  const now = new Map(
    snapshot.sheets.flatMap((sheet) => (sheet.tables ?? []).map((table) => [table.id, table])),
  );
  const names = new Map(
    tables.flatMap(({ worksheetTable: id, worksheetTableName: name }) => {
      const current = now.get(id ?? "");
      return current === undefined || name === undefined
        ? []
        : [[current.name.toLowerCase(), name]];
    }),
  );
  // Another table can have the name now that one of the model's had at import.
  const imported = new Set([...names.values()].map((name) => name.toLowerCase()));
  for (const { id, name } of now.values()) {
    const key = name.toLowerCase();
    if (!names.has(key) && imported.has(key)) names.set(key, id);
  }
  const imported_name = (table: string, piece: string) => {
    const name = names.get(table.toLowerCase());
    return name === undefined ? piece : daxTable(name);
  };
  const as_imported = <Entry extends { readonly formula: string }>(entries?: readonly Entry[]) =>
    entries?.map((entry) => ({ ...entry, formula: withDaxTables(entry.formula, imported_name) }));
  const model = snapshot.workbook.dataModel;
  const needs = snapshot.sheets.flatMap((sheet) =>
    (sheet.pivots ?? []).flatMap((pivot) => {
      if (!("model" in pivot.source)) return [];
      const { fields } = pivot.source.model;
      const columns = fields.map(({ table, column }) => [
        table,
        column,
        now.get(table)?.columns.find((candidate) => candidate.id === column)?.name,
      ]);
      const summaries = pivot.values.map((value) =>
        "measure" in value
          ? [value.measure]
          : [fields[value.field]?.table, fields[value.field]?.column, value.aggregation],
      );
      return [...columns, ...summaries].map((need) => JSON.stringify(need));
    }),
  );
  return textDigest(
    JSON.stringify(
      canonical([
        model
          ? {
              ...model,
              measures: as_imported(model.measures),
              calculatedColumns: as_imported(model.calculatedColumns),
            }
          : null,
        snapshot.workbook.queries ?? [],
        [...new Set(needs)].sort(),
      ]),
    ),
  );
}

/** Fingerprint of one external link; its retained part is valid only while a link matches it. */
export function externalLinkDigest(link: ExternalLink): string {
  return textDigest(JSON.stringify(canonical(link)));
}

export function queryWarning(context: XlsxCodecContext, message: string, part?: string): void {
  emitWarning(context, { code: "query-loss", message, ...(part ? { part } : {}) });
}
