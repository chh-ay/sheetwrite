import type { CellChange, GridSettings } from "handsontable";

import "handsontable/styles/handsontable.css";
import "handsontable/styles/ht-theme-main.css";
import {
  afterNextPaint,
  firstFrameWhere,
  PhaseLog,
  publishFailure,
  reportLoad,
  requiredElement,
  wireInteractions,
} from "./cold-start-page-kit.js";
import {
  type BulkWriteMode,
  type BulkWriteReport,
  bulkWriteCells,
  COLD_START_COL,
  COLD_START_COLUMNS,
  COLD_START_DEFAULT_ROWS,
  isCompletedRow,
  makeColdStartRows,
} from "./cold-start-protocol.js";
import { createHandsontable } from "./handsontable-runtime.js";

// The Handsontable page of the cold-start suite (cold-start-bench.ts): the
// task list from cold-start-protocol.ts with its completed rows read-only and
// Status and Priority as dropdown columns.

// Every import has run by now: this is when the page's own code starts.
const SCRIPT_START_MS = performance.now();
const BULK_WRITE_SOURCE = "cold-start-bulk-write";

function column_settings(): GridSettings["columns"] {
  return COLD_START_COLUMNS.map((column, index) => {
    if (column.type === "dropdown")
      return { data: index, type: "dropdown", source: [...(column.source ?? [])] };
    return { data: index, type: column.type === "number" ? "numeric" : "text" };
  });
}

async function start(): Promise<void> {
  const phases = new PhaseLog();
  phases.mark("script start", SCRIPT_START_MS);
  const host = requiredElement("#grid-host", HTMLDivElement);
  const row_count = Number(
    new URLSearchParams(location.search).get("rows") ?? COLD_START_DEFAULT_ROWS,
  );
  const rows = phases.run("rows", () => makeColdStartRows(row_count));
  const first_task = String(rows[0]?.[COLD_START_COL.task]);
  const first_values = firstFrameWhere(() => {
    const cell = host
      .querySelector(".ht_master .htCore tbody tr:first-child")
      ?.querySelectorAll("td")[COLD_START_COL.task];
    return (
      cell?.textContent === first_task &&
      cell.checkVisibility({ visibilityProperty: true, opacityProperty: true })
    );
  });

  host.classList.add("ht-theme-main");
  const hot = phases.run("create grid", () =>
    createHandsontable(
      host,
      {
        data: rows,
        columns: column_settings(),
        colHeaders: COLD_START_COLUMNS.map((column) => column.header),
        colWidths: COLD_START_COLUMNS.map((column) => column.width),
        rowHeaders: true,
        width: "100%",
        height: "100%",
        cells: (row) =>
          rows[row] !== undefined && isCompletedRow(rows[row]) ? { readOnly: true } : {},
        licenseKey: "non-commercial-and-evaluation",
      },
      ["addHook", "removeHook", "destroy", "getDataAtCell", "setDataAtCell"],
    ),
  );

  const bulk_write = async (mode: BulkWriteMode, pass: number): Promise<BulkWriteReport> => {
    const writes = bulkWriteCells(rows, pass);
    // The dropdown columns validate their values, which makes a write finish
    // in a later task: it is applied when `afterChange` has seen every cell.
    const applied = Promise.withResolvers<void>();
    let changed_cells = 0;
    const on_change = (changes: CellChange[] | null, source: string): void => {
      if (source !== BULK_WRITE_SOURCE) return;
      changed_cells += changes?.length ?? 0;
      if (changed_cells >= writes.length) applied.resolve();
    };
    hot.addHook("afterChange", on_change);
    const started = performance.now();
    if (mode === "batch") {
      hot.setDataAtCell(
        writes.map((write): [number, number, string | number] => [
          write.row,
          write.col,
          write.value,
        ]),
        BULK_WRITE_SOURCE,
      );
    } else {
      for (const write of writes)
        hot.setDataAtCell(write.row, write.col, write.value, BULK_WRITE_SOURCE);
    }
    await applied.promise;
    const apply_ms = performance.now() - started;
    hot.removeHook("afterChange", on_change);
    await afterNextPaint();
    const painted_ms = performance.now() - started;
    return {
      mode,
      cells: writes.length,
      applyMs: apply_ms,
      paintedMs: painted_ms,
      verifiedCells: writes.filter(
        (write) => hot.getDataAtCell(write.row, write.col) === write.value,
      ).length,
    };
  };
  wireInteractions(() => requiredElement(".ht_master .wtHolder", HTMLDivElement), bulk_write);

  await reportLoad({
    grid: "handsontable",
    rules: null,
    rows: row_count,
    firstValuesFrameMs: await first_values,
    coverRemovedMs: null,
    phases: phases.spans,
  });
}

start().catch(publishFailure);
