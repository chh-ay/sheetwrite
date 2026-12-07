// `@sheetwrite/core/pivots`: the pivots add-on. Pivots compute, display,
// undo, sync and round-trip through XLSX in every grid; the add-on gives a
// grid their UI: the field list, the PivotTable menu, the field and +/-
// buttons, Show Details, typed item names, GETPIVOTDATA pointing, the pivot
// dialogs, the PivotTable Analyze and Design tabs, Insert › PivotTable and
// the data model's panels. A page that does not import this entry carries
// none of it.

import { GridImpl } from "./grid.js";
import { attachPivotUi, pivotUiFor } from "./panels/pivot-triggers.js";
import { setPivotUi } from "./pivot-ui.js";
import type { SheetwriteAddon } from "./types/addon.js";

/**
 * Give every grid created afterwards the pivot UI. Install it with
 * `initSheetwrite({ addons: [pivotsAddon()] })`.
 *
 * @returns The add-on, named `"pivots"`.
 */
export function pivotsAddon(): SheetwriteAddon {
  return {
    name: "pivots",
    setup() {
      setPivotUi(pivotUiFor);
    },
    grid({ grid }) {
      if (grid instanceof GridImpl) return attachPivotUi(grid);
    },
  };
}
