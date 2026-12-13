// Which retained OOXML graphs of an imported workbook stay valid after a
// committed edit. A graph lists the sheets whose values or layout it
// depends on; an edit that touches one of them drops the graph.

import { patchSheetId } from "../operation-facts.js";
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, Sheet, XlsxSourceSnapshot } from "../types/document.js";

/** Edits that move or resize cells, and so the anchors of retained OOXML drawings. */
const XLSX_LAYOUT_OPS: ReadonlySet<DocumentOp["op"]> = new Set([
  "addRows",
  "removeRows",
  "moveRows",
  "addColumns",
  "removeColumns",
  "moveColumns",
  "setColumn",
  "setRowMeta",
  "addMerge",
  "removeMerge",
]);

/**
 * `source` without the retained graphs that `patches`, committed to a
 * workbook of `sheets`, may have made stale, or undefined when every graph
 * stays. Costs O(patches + graphs) and never reads cells; undo cannot
 * restore a dropped graph because the original package is not kept.
 */
export function withoutStaleXlsxGraphs(
  source: XlsxSourceSnapshot,
  sheets: readonly Sheet[],
  patches: readonly DocumentOp[],
): XlsxSourceSnapshot | undefined {
  const values_touched = new Set<SheetId>();
  const layout_touched = new Set<SheetId>();
  for (const patch of patches) {
    // A native chart reads cells but changes neither values nor layout, so retained
    // drawings and charts stay valid beside it; a slicer writes no cell either.
    if (
      patch.op === "setChart" ||
      patch.op === "removeChart" ||
      patch.op === "setSlicer" ||
      patch.op === "removeSlicer" ||
      patch.op === "setPicture" ||
      patch.op === "removePicture"
    ) {
      continue;
    }
    if (
      patch.op === "setNamedRange" ||
      patch.op === "removeNamedRange" ||
      patch.op === "setCalculation" ||
      patch.op === "setExternalLinks"
    ) {
      // A chart or pivot may read through a defined name, whose target is not tracked,
      // and a calculation change can move any formula result.
      for (const sheet of sheets) values_touched.add(sheet.id);
      continue;
    }
    const sheet = patchSheetId(patch);
    if (sheet === null) continue;
    values_touched.add(sheet);
    if (XLSX_LAYOUT_OPS.has(patch.op)) layout_touched.add(sheet);
  }

  const live = new Map(sheets.map((sheet) => [sheet.id, sheet.name]));
  const dropped = new Set(source.dropped);
  const graphs = source.graphs.filter((graph) => {
    const valid =
      (graph.sheetId === undefined || live.has(graph.sheetId)) &&
      graph.dependencies.every((dependency) =>
        dependency.scope === "values"
          ? live.get(dependency.sheetId) === dependency.name &&
            !values_touched.has(dependency.sheetId)
          : live.has(dependency.sheetId) && !layout_touched.has(dependency.sheetId),
      );
    if (!valid) dropped.add(graph.target);
    return valid;
  });
  if (graphs.length === source.graphs.length) return undefined;

  const members = new Set(graphs.flatMap((graph) => graph.parts));
  return {
    parts: source.parts.filter((part) => members.has(part.name)),
    graphs,
    dropped: [...dropped],
  };
}
