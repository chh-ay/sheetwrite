import {
  type ColumnarData,
  createGrid,
  type DataValidationRule,
  DEFAULT_THEME,
  initSheetwrite,
  type ProtectedRange,
  renderGridSkeleton,
  type Sheet,
  type Workbook,
} from "@sheetwrite/core";

import "@sheetwrite/core/styles.css";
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
  COLD_START_COLUMNS,
  COLD_START_DEFAULT_ROWS,
  type ColdStartRow,
  type ColdStartRules,
  isCompletedRow,
  makeColdStartRows,
} from "./cold-start-protocol.js";

// The Sheetwrite page of the cold-start suite (cold-start-bench.ts), set up as
// `renderGridSkeleton` documents it: the skeleton shows first, the engine
// loads while the page builds its data, and the grid replaces the skeleton.
// The task list's completed rows are protected ranges that the resolver
// denies, and Status and Priority have list rules with in-cell dropdowns.
// `?rules=after-mount` creates the grid without them and sets them on it after.

// Every import has run by now: this is when the page's own code starts.
const SCRIPT_START_MS = performance.now();
const SHEET = "tasks";
/** Text pixels are darker than this; grid lines, fills and the background are lighter. */
const INK_LUMINANCE = 100;
/** Fewer dark pixels than this in the probed rows is no text yet. */
const INK_PIXELS = 20;
/** The probe reads body rows 2 and 3, below the active cell's ring in row 0. */
const PROBE_FIRST_ROW = 2;
const PROBE_ROWS = 2;
/** Past the row numbers and the ID column, so only task text can be dark there. */
const PROBE_LEFT_PX = 130;

function sheet_shape(row_count: number): Sheet {
  return {
    id: SHEET,
    name: "Tasks",
    rowCount: row_count,
    columns: COLD_START_COLUMNS.map((column) => ({
      key: column.key,
      header: column.header,
      width: column.width,
      type: column.type === "number" ? "number" : "text",
    })),
  };
}

function validation_rules(row_count: number): DataValidationRule[] {
  return COLD_START_COLUMNS.flatMap((column, col) =>
    column.type === "dropdown"
      ? [
          {
            id: `${column.key}-choices`,
            range: { sheet: SHEET, start: { row: 0, col }, end: { row: row_count - 1, col } },
            condition: { kind: "list", values: [...(column.source ?? [])] },
            policy: "reject",
          },
        ]
      : [],
  );
}

function protected_ranges(rows: readonly ColdStartRow[]): ProtectedRange[] {
  const last_col = COLD_START_COLUMNS.length - 1;
  const ranges: ProtectedRange[] = [];
  rows.forEach((row, index) => {
    if (!isCompletedRow(row)) return;
    ranges.push({
      id: `completed-${index}`,
      range: { sheet: SHEET, start: { row: index, col: 0 }, end: { row: index, col: last_col } },
      label: "Completed task",
    });
  });
  return ranges;
}

/** The row arrays as columns: numbers in typed arrays, text in plain ones. */
function to_columnar(rows: readonly ColdStartRow[]): ColumnarData {
  const columns: ColumnarData["columns"] = {};
  COLD_START_COLUMNS.forEach((column, col) => {
    if (column.type === "number") {
      columns[column.key] = Float64Array.from(rows, (row) => Number(row[col]));
    } else {
      columns[column.key] = rows.map((row) => String(row[col] ?? ""));
    }
  });
  return { rowCount: rows.length, columns };
}

/** Whether body rows 2 and 3 of `canvas` hold dark text pixels, read through a copy. */
function shows_text(canvas: HTMLCanvasElement, probe: CanvasRenderingContext2D): boolean {
  const scale = canvas.width / canvas.clientWidth;
  const left = Math.round(PROBE_LEFT_PX * scale);
  const top = Math.round(
    (DEFAULT_THEME.headerHeight + PROBE_FIRST_ROW * DEFAULT_THEME.rowHeight) * scale,
  );
  const width = canvas.width - left;
  const height = Math.round(PROBE_ROWS * DEFAULT_THEME.rowHeight * scale);
  if (width <= 0 || top + height > canvas.height) return false;

  probe.canvas.width = width;
  probe.canvas.height = height;
  probe.drawImage(canvas, left, top, width, height, 0, 0, width, height);
  const pixels = probe.getImageData(0, 0, width, height).data;
  let ink = 0;
  for (let offset = 0; offset < pixels.length; offset += 4) {
    const red = pixels[offset] ?? 255;
    const green = pixels[offset + 1] ?? 255;
    const blue = pixels[offset + 2] ?? 255;
    const alpha = pixels[offset + 3] ?? 0;
    if (alpha > 0 && 0.2126 * red + 0.7152 * green + 0.0722 * blue < INK_LUMINANCE) ink++;
  }
  return ink >= INK_PIXELS;
}

async function start(): Promise<void> {
  const phases = new PhaseLog();
  phases.mark("script start", SCRIPT_START_MS);
  const host = requiredElement("#grid-host", HTMLDivElement);
  const params = new URLSearchParams(location.search);
  const rules: ColdStartRules = params.get("rules") === "after-mount" ? "after-mount" : "initial";
  const row_count = Number(params.get("rows") ?? COLD_START_DEFAULT_ROWS);
  const shape: Workbook = { activeSheet: SHEET, sheets: [sheet_shape(row_count)] };

  phases.run("skeleton", () => renderGridSkeleton(host, { workbook: shape }));
  const engine_started = performance.now();
  const engine = initSheetwrite();

  const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  if (!probe) throw new Error("the page cannot read canvas pixels");
  const first_values = firstFrameWhere(() => {
    const canvas = host.querySelector("canvas.sheetwrite-canvas");
    if (!(canvas instanceof HTMLCanvasElement)) return false;
    if (!canvas.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return false;
    const skeleton = host.querySelector(".sheetwrite-skeleton");
    if (skeleton && !skeleton.classList.contains("sheetwrite-cover-out")) return false;
    return shows_text(canvas, probe);
  });

  const rows = phases.run("rows", () => makeColdStartRows(row_count));
  const data = phases.run("row conversion", () => to_columnar(rows));
  const validation = validation_rules(row_count);
  const protection = phases.run("protected ranges", () => protected_ranges(rows));
  const sheet: Sheet =
    rules === "initial"
      ? { ...sheet_shape(row_count), validationRules: validation, protectedRanges: protection }
      : sheet_shape(row_count);
  await phases.wait("engine load", engine, engine_started);

  const grid = phases.run("create grid", () =>
    createGrid(host, {
      workbook: { activeSheet: SHEET, sheets: [sheet] },
      data,
      protectionResolver: () => "deny",
    }),
  );
  if (rules === "after-mount") {
    phases.run("rules after mount", () => {
      for (const rule of validation) grid.setValidationRule(rule);
      for (const range of protection) grid.setProtectedRange(range);
    });
  }

  const bulk_write = async (mode: BulkWriteMode, pass: number): Promise<BulkWriteReport> => {
    const writes = bulkWriteCells(rows, pass);
    const patches = writes.map((write) => ({
      op: "set" as const,
      addr: { sheet: SHEET, row: write.row, col: write.col },
      value: { kind: "literal" as const, value: write.value },
    }));
    const started = performance.now();
    const results =
      mode === "batch"
        ? [grid.applyTransaction({ patches })]
        : patches.map((patch) => grid.applyTransaction({ patches: [patch] }));
    const apply_ms = performance.now() - started;
    const refused = results.find((result) => result.status !== "applied");
    if (refused) throw new Error(`the bulk write was ${refused.status}`);
    await afterNextPaint();
    const painted_ms = performance.now() - started;
    return {
      mode,
      cells: writes.length,
      applyMs: apply_ms,
      paintedMs: painted_ms,
      verifiedCells: writes.filter(
        (write) =>
          grid.getCellText({ sheet: SHEET, row: write.row, col: write.col }) ===
          String(write.value),
      ).length,
    };
  };
  wireInteractions(() => requiredElement(".sheetwrite-scroller", HTMLDivElement), bulk_write);

  const first_values_ms = await first_values;
  const cover_removed_ms = await firstFrameWhere(
    () => host.querySelector(".sheetwrite-skeleton") === null,
  );
  await reportLoad({
    grid: "sheetwrite",
    rules,
    rows: row_count,
    firstValuesFrameMs: first_values_ms,
    coverRemovedMs: cover_removed_ms,
    phases: phases.spans,
  });
}

start().catch(publishFailure);
