// What a workbook saved by an older version needs before today's checks.

type Fields = Record<string, unknown>;

function is_fields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function has_one_range(entry: unknown): entry is Fields {
  return is_fields(entry) && Object.hasOwn(entry, "range") && !Object.hasOwn(entry, "ranges");
}

/** Up to 0.8 a link and a protected range had one `range`, and a link its own `style`. */
function with_ranges(entries: unknown): unknown {
  if (!Array.isArray(entries) || !entries.some(has_one_range)) return entries;

  return entries.map((entry: unknown) => {
    if (!has_one_range(entry)) return entry;

    const { range, style: _style, ...kept } = entry;
    return { ...kept, ranges: [range] };
  });
}

/**
 * `snapshot` in today's form. It is returned as it is when nothing in it is old, and
 * is never changed. Call it after the walk that proves plain JSON data.
 */
export function upgradeOldSnapshot(snapshot: unknown): unknown {
  if (!is_fields(snapshot) || !Array.isArray(snapshot.sheets)) return snapshot;

  let is_old = false;
  const sheets = snapshot.sheets.map((sheet: unknown) => {
    if (!is_fields(sheet)) return sheet;

    const hyperlinks = with_ranges(sheet.hyperlinks);
    const protected_ranges = with_ranges(sheet.protectedRanges);
    if (hyperlinks === sheet.hyperlinks && protected_ranges === sheet.protectedRanges) return sheet;

    is_old = true;
    return { ...sheet, hyperlinks, protectedRanges: protected_ranges };
  });

  return is_old ? { ...snapshot, sheets } : snapshot;
}
