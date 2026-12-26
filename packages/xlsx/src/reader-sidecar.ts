import type {
  CellHyperlink,
  Column,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  PivotDefinition,
  SheetSnapshot,
  Style,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import { sheetNameKey } from "@sheetwrite/core/codec";

import { META_MARKER, META_STEM } from "./format.js";
import { type SavedMarks, slop_read_marks } from "./marks.slop.js";
import { columnsWithNewFormat } from "./reader-columns.js";
import type { ParsedSheet } from "./reader-types.js";
import { boundedErrorText, emitWarning, type XlsxCodecContext } from "./resources.js";
import { pivotsLeftOutByVersion1, sidecarFromVersion1 } from "./sidecar-from-version-1.js";
import { readableMetadata } from "./sidecar-repair.js";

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
  /** The pivots of `snapshot` that 0.8 left out of the file, though it could have them now. */
  readonly pivotsLeftOut: ReadonlySet<PivotDefinition>;
  /** Another program has saved the file since. It may have moved cells, and deleted things on purpose. */
  readonly savedByOthers: boolean;
  /** What the areas of the hidden names are, which moved along with the cells. */
  readonly marks: SavedMarks;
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
    const { marks, ...saved } = { ...JSON.parse(json) };
    const today = sidecarFromVersion1(saved, (lost_in, message) =>
      emitWarning(context, {
        code: "format-loss",
        message: boundedErrorText(message),
        sheet: lost_in,
      }),
    );
    const read = readableMetadata(today, context);
    if ("snapshot" in read) {
      const formats_from_type = columnsWithNewFormat(saved, read.snapshot);
      return {
        snapshot: read.snapshot,
        formatsFromType: formats_from_type,
        pivotsLeftOut: pivotsLeftOutByVersion1(saved, read.snapshot),
        savedByOthers: !sheet.beginsAsMetadata,
        marks: slop_read_marks(marks),
      };
    }
    reason = read.fault;
  } catch (error) {
    // Malformed or too deeply nested JSON gets the same warning as an invalid
    // snapshot; any other error is a bug and fails the import.
    if (!(error instanceof SyntaxError || error instanceof RangeError)) throw error;
  }
  emitWarning(context, {
    code: "invalid-metadata",
    message: boundedErrorText(`Ignored unreadable or invalid Sheetwrite metadata${reason}`),
    sheet: sheet.name,
    lost: "All protected ranges",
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
  }
}

const BORDER_SIDES = ["left", "right", "top", "bottom"] as const;

/** What a rule's format says in a file, the same for each way to say it. */
function projected_conditional_style({ font, fill, borders, alignment }: Style): string {
  const sides = BORDER_SIDES.map((side) => {
    const line = borders?.[side];
    return line?.style === "none" ? null : (line ?? null);
  });
  const said = { font: font ?? {}, fill: fill ?? {}, alignment: alignment ?? {}, sides };
  return sorted_json(said).toLowerCase();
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
