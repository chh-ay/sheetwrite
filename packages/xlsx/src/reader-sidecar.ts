import type {
  CellHyperlink,
  CellStyle,
  Column,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import { sheetNameKey } from "@sheetwrite/core/codec";

import { META_MARKER, META_STEM } from "./format.js";
import type { ParsedSheet } from "./reader-types.js";
import {
  boundedErrorText,
  emitWarning,
  validateCodecSnapshot,
  type XlsxCodecContext,
} from "./resources.js";

export function uniqueSheetId(name: string, order: number, used: Set<string>): string {
  const stem =
    name
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, "-")
      .replace(/^-+|-+$/g, "") || `sheet-${order + 1}`;
  let id = stem;
  let suffix = 2;
  while (used.has(id)) id = `${stem}-${suffix++}`;
  used.add(id);
  return id;
}

/**
 * The sidecar sheet that holds each worksheet's Sheetwrite metadata, by
 * worksheet order. A worksheet takes the sidecar sheet of the same name
 * first; a worksheet without one then takes the sidecar sheet at its order,
 * if no other worksheet claimed it (a renamed sheet). Each sidecar sheet and
 * each sheet ID is claimed at most once, so a sheet inserted before a known
 * sheet gets a new identity.
 */
export function claimSidecarSheets(
  sources: readonly ParsedSheet[],
  metadata: WorkbookSnapshot | null,
  context: XlsxCodecContext,
): (SheetSnapshot | undefined)[] {
  const claims: (SheetSnapshot | undefined)[] = sources.map(() => undefined);
  if (!metadata) return claims;

  const claimed_ids = new Set<string>();
  const claim = (order: number, meta: SheetSnapshot | undefined): boolean => {
    if (!meta || claimed_ids.has(meta.id)) return false;
    claimed_ids.add(meta.id);
    claims[order] = meta;
    return true;
  };

  sources.forEach((source, order) => {
    const key = sheetNameKey(source.name);
    claim(
      order,
      metadata.sheets.find((candidate) => sheetNameKey(candidate.name) === key),
    );
  });

  sources.forEach((source, order) => {
    if (claims[order]) return;
    const ordinal = metadata.sheets.find((candidate) => candidate.order === order);
    if (!claim(order, ordinal)) return;
    emitWarning(context, {
      code: "invalid-metadata",
      message: `Reconciled renamed worksheet ${source.name} to sidecar identity by stable ordinal`,
      sheet: source.name,
    });
  });

  return claims;
}

/** What Sheetwrite's hidden sheet says. A file without one has no snapshot. */
export interface SheetwriteMetadata {
  readonly snapshot: WorkbookSnapshot | null;
  /**
   * The columns of `snapshot` that have their number format from the `type` that columns had up to
   * 0.8. That version wrote a `text` column as General, so General in the file isn't an edit there.
   */
  readonly formatsFromType: ReadonlySet<Column>;
}

/** The columns of `snapshot` with a number format that isn't in `saved`, which it was read from. */
function formats_not_saved(saved: WorkbookSnapshot, snapshot: WorkbookSnapshot): Set<Column> {
  const found = new Set<Column>();
  for (const [order, sheet] of snapshot.sheets.entries()) {
    for (const [col, column] of sheet.columns.entries()) {
      const before = saved.sheets[order]?.columns[col];
      const old_style: CellStyle | undefined = before?.cellStyle;
      if (column.numberFormat && !before?.numberFormat && !old_style?.numberFormat) {
        found.add(column);
      }
    }
  }
  return found;
}

export function metadataFromSheet(
  sheet: ParsedSheet,
  context: XlsxCodecContext,
): SheetwriteMetadata | null {
  if (!sheet.name.startsWith(META_STEM)) return null;
  const ordered = sheet.valuesIn({ r0: 0, c0: 0, r1: Math.max(0, sheet.rowCount - 1), c1: 0 });
  const marker = ordered[0]?.value;
  if (marker?.kind !== "literal" || marker.value !== META_MARKER) return null;
  let json = "";
  for (const cell of ordered.slice(1)) {
    if (cell.value.kind === "literal" && typeof cell.value.value === "string")
      json += cell.value.value;
  }
  let reason = "";
  try {
    const saved = JSON.parse(json);
    const checked = validateCodecSnapshot(saved, context);
    if (checked.ok) {
      return { snapshot: checked.value, formatsFromType: formats_not_saved(saved, checked.value) };
    }
    const [first] = checked.errors;
    if (first) reason = `: ${first.path}: ${first.message}`;
  } catch (error) {
    // Malformed or too deeply nested JSON gets the same warning as an invalid
    // snapshot; any other error is a bug and fails the import.
    if (!(error instanceof SyntaxError || error instanceof RangeError)) throw error;
  }
  emitWarning(context, {
    code: "invalid-metadata",
    message: boundedErrorText(`Ignored unreadable or invalid Sheetwrite metadata${reason}`),
    sheet: sheet.name,
  });
  return null;
}

/**
 * A dashboard sheet from its Sheetwrite metadata: its items, pivots and
 * charts, with no cells. The worksheet's static values and charts are not
 * read, because the export writes them again from the dashboard.
 */
export function restoredDashboard(
  meta: SheetSnapshot,
  id: string,
  name: string,
  order: number,
  state: string | undefined,
): SheetSnapshot {
  return {
    id,
    name,
    order,
    ...(state === "hidden" || state === "veryHidden" ? { visibility: state } : {}),
    kind: "dashboard",
    ...(meta.dashboard ? { dashboard: structuredClone(meta.dashboard) } : {}),
    rowCount: 0,
    columns: [],
    ...(meta.pivots ? { pivots: structuredClone(meta.pivots) } : {}),
    ...(meta.charts ? { charts: structuredClone(meta.charts) } : {}),
    cells: [],
  };
}

/**
 * Restore what only Sheetwrite's metadata holds, once the sheets' formulas
 * are in editor spelling, as the metadata writes them.
 */
export function restoreSidecarFields(
  snapshot: WorkbookSnapshot,
  claims: readonly (SheetSnapshot | undefined)[],
): void {
  for (const sheet of snapshot.sheets) {
    const meta = claims[sheet.order];
    if (sheet.conditionalFormats && meta?.conditionalFormats) {
      sheet.conditionalFormats = reconcile_conditional_formats(
        sheet.conditionalFormats,
        meta.conditionalFormats,
      );
    }
    if (!meta || sheet.cells.length === 0) continue;
    // Index the sidecar, which holds only the cells it restores, so the sheet's
    // cells are scanned once instead of indexed.
    const sidecar_cells = new Map<number, SnapshotCell[]>();
    for (const block of meta.cells) {
      for (const sidecar of block.cells) {
        const row = block.startRow + sidecar.rowOffset;
        const col = block.startCol + sidecar.colOffset;
        const offset = row * sheet.columns.length + col;
        const restored = sidecar_cells.get(offset);
        if (restored) restored.push(sidecar);
        else sidecar_cells.set(offset, [sidecar]);
      }
    }
    if (sidecar_cells.size === 0) continue;
    for (const existing of sheet.cells[0]?.cells ?? []) {
      const offset = existing.rowOffset * sheet.columns.length + existing.colOffset;
      for (const sidecar of sidecar_cells.get(offset) ?? []) {
        const sidecar_border = sidecar.style?.border;
        const has_exact_width = Object.values(sidecar_border ?? {}).some(
          (border) => border.width !== undefined && border.width !== 1 && border.width !== 2,
        );
        if (has_exact_width) {
          existing.style = structuredClone(sidecar.style);
        }
      }
    }
  }
}

function projected_conditional_style(style: CellStyle): string {
  const color = (value: string | undefined): string | undefined =>
    value?.replace(/^#/, "").toUpperCase();
  const projected: CellStyle = {
    ...(style.bold ? { bold: true } : {}),
    ...(style.italic ? { italic: true } : {}),
    ...(style.underline ? { underline: style.underline } : {}),
    ...(style.strikethrough ? { strikethrough: true } : {}),
    ...(style.fontSize !== undefined ? { fontSize: style.fontSize } : {}),
    ...(style.color ? { color: `#${color(style.color)}` } : {}),
    ...(style.backgroundColor ? { backgroundColor: `#${color(style.backgroundColor)}` } : {}),
    ...(style.align ? { align: style.align } : {}),
    ...(style.wrap ? { wrap: true } : {}),
  };
  const borders: NonNullable<CellStyle["border"]> = {};
  for (const side of ["top", "right", "bottom", "left"] as const) {
    const value = style.border?.[side] ?? style.border?.all;
    if (!value) continue;
    borders[side] = {
      ...(value.color ? { color: `#${color(value.color)}` } : {}),
      style: value.style === "dashed" ? "dashed" : value.style === "dotted" ? "dotted" : "solid",
      width:
        value.style === "dotted"
          ? 1
          : value.style === "dashed" && (value.width ?? 1) >= 2
            ? 2
            : (value.width ?? 1) >= 2
              ? 2
              : 1,
    };
  }
  if (Object.keys(borders).length > 0) projected.border = borders;
  return JSON.stringify(projected);
}

/** `value` as JSON with each object's keys sorted, so key order does not matter. */
function sorted_json(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(sorted_json).join(",")}]`;
  if (typeof value === "object" && value !== null) {
    const entries = Object.entries(value).sort(([left], [right]) => (left < right ? -1 : 1));
    return `{${entries.map(([key, entry]) => `${JSON.stringify(key)}:${sorted_json(entry)}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

function conditional_predicate_fingerprint(predicate: ConditionalFormatPredicate): string {
  if (predicate.kind === "contains") {
    return JSON.stringify({
      kind: predicate.kind,
      text: predicate.text,
      matchCase: predicate.matchCase === true,
    });
  }
  return sorted_json(predicate);
}

/** A rule's areas as row and column numbers, sheet left out. */
function areas_fingerprint(rule: ConditionalFormatRule): string {
  return JSON.stringify(
    [rule.range, ...(rule.ranges ?? [])].map(({ start, end }) => [
      start.row,
      start.col,
      end.row,
      end.col,
    ]),
  );
}

/** Each rule, with the style of the sidecar rule it matches. */
function reconcile_conditional_formats(
  native_rules: readonly ConditionalFormatRule[],
  sidecar_rules: readonly ConditionalFormatRule[],
): ConditionalFormatRule[] {
  const remaining = new Set(sidecar_rules.map((_, index) => index));
  return native_rules.map((native) => {
    const native_areas = areas_fingerprint(native);
    const match = sidecar_rules.findIndex(
      (sidecar, index) =>
        remaining.has(index) &&
        areas_fingerprint(sidecar) === native_areas &&
        conditional_predicate_fingerprint(sidecar.when) ===
          conditional_predicate_fingerprint(native.when) &&
        sidecar.stopIfTrue === native.stopIfTrue &&
        projected_conditional_style(sidecar.style) === projected_conditional_style(native.style),
    );
    const sidecar = sidecar_rules[match];
    if (!sidecar) return structuredClone(native);
    remaining.delete(match);
    return {
      ...structuredClone(native),
      style: structuredClone(sidecar.style),
    };
  });
}

/**
 * The file has an element for each range of a link. Links in Sheetwrite's own
 * metadata that the file still holds whole keep their id and ranges.
 */
export function reconcileHyperlinks(
  nativeLinks: readonly CellHyperlink[],
  sidecarLinks: readonly CellHyperlink[] | undefined,
): CellHyperlink[] {
  const keys = ({ ranges, display, target }: CellHyperlink) =>
    ranges.map(({ start, end }) => JSON.stringify([start, end, display, target]));

  const places = new Map<string, number>();
  for (const [place, native] of nativeLinks.entries()) {
    for (const key of keys(native)) if (!places.has(key)) places.set(key, place);
  }

  const links: (CellHyperlink | null)[] = nativeLinks.map((native) => structuredClone(native));
  for (const sidecar of sidecarLinks ?? []) {
    const sidecar_keys = keys(sidecar);
    const found = sidecar_keys.flatMap((key) => places.get(key) ?? []);
    const [first] = found;
    if (first === undefined || found.length < sidecar_keys.length) continue;

    for (const key of sidecar_keys) places.delete(key);
    for (const place of found) links[place] = null;
    links[first] = structuredClone(sidecar);
  }

  return links.filter((link) => link !== null);
}
