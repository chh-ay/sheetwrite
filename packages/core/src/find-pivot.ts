// Finds a pivot by its ID on any sheet. Charts, slicers and panels name pivots
// that way; it is apart from pivot.ts so that they load nothing else.

import type { Sheet } from "./types/document.js";
import type { PivotDefinition } from "./types/pivot.js";

/** The pivot with ID `id` and its sheet; pivot IDs are unique in the workbook. */
export function findPivot(
  sheets: readonly Sheet[],
  id: string | undefined,
): { sheet: Sheet; pivot: PivotDefinition } | undefined {
  if (id === undefined) return undefined;
  for (const sheet of sheets) {
    const pivot = sheet.pivots?.find((candidate) => candidate.id === id);
    if (pivot !== undefined) return { sheet, pivot };
  }

  return undefined;
}
