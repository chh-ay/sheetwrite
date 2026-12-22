import type { WorkbookSnapshot } from "@sheetwrite/core";
import { type BorrowedScalarSort, borrowScalarSort, type ScalarSort } from "@sheetwrite/core/codec";

/** Runs `read` with Excel's order of pivot items; an engine is borrowed only when `read` asks for it. */
export async function withPivotSort<T>(
  read: (sort_items: () => Promise<ScalarSort>) => Promise<T>,
): Promise<T> {
  let borrowed: BorrowedScalarSort | undefined;
  try {
    return await read(async () => (borrowed ??= await borrowScalarSort()).sort);
  } finally {
    borrowed?.release();
  }
}

/** Excel's order of pivot items for a workbook that has pivots, until `release`. */
export async function borrowPivotSort(
  snapshot: WorkbookSnapshot,
): Promise<BorrowedScalarSort | undefined> {
  const has_pivots = snapshot.sheets.some((sheet) => (sheet.pivots?.length ?? 0) > 0);
  return has_pivots ? borrowScalarSort() : undefined;
}
