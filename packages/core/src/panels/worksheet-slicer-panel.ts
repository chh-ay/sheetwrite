// Excel's slicer and timeline dialogs for worksheets: Insert Slicers and
// Insert Timelines list the fields of the PivotTable at the active cell, Report
// Connections the PivotTables of the same source, Filter Connections the
// slicers and timelines of the PivotTable's source, and Slicer Settings a
// slicer's name, caption, sort and items with no data. Each submit is one
// transaction, so one undo takes it back.

import { h } from "../dom.js";
import { numberFormatDateKind } from "../number-format-kind.js";
import { reportConnectionOps, slicerPivots, workbookSlicers } from "../slicers.js";
import { storeEngine } from "../store/engine-registry.js";
import type { ChartAnchor } from "../types/chart.js";
import type { DocumentOp, Sheet } from "../types/document.js";
import type { Grid, GridPanel } from "../types/grid.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { SheetSlicer, SlicerItemsWithNoData } from "../types/slicer.js";
import {
  panelActions,
  panelCheckbox,
  panelField,
  panelSection,
  panelStatus,
  panelSubmit,
  panelTextInput,
  rejectionMessage,
} from "./panel-dom.js";
import { selectedPivot } from "./selected-pivot.js";

/** Excel's size of a new slicer and timeline, in CSS pixels. */
const NEW_SIZE: Readonly<Record<SheetSlicer["kind"], { width: number; height: number }>> = {
  slicer: { width: 180, height: 240 },
  timeline: { width: 320, height: 140 },
};
/** Excel cascades the slicers of one Insert Slicers by this many pixels each. */
const CASCADE = 24;

/** The pivot at the active cell, with its sheet; null when the cell is in none. */
function focus_pivot(grid: Grid): { sheet: string; pivot: PivotDefinition } | null {
  const placed = selectedPivot(grid);
  if (placed === null) return null;
  const sheet = grid.store
    .getWorkbook()
    .sheets.find((candidate) => candidate.id === placed.range.sheet);
  const pivot = sheet?.pivots?.find((candidate) => candidate.id === placed.id);
  return sheet && pivot ? { sheet: sheet.id, pivot } : null;
}

/** `base`, or `base 1`, `base 2`… : the first name no slicer or timeline of the workbook has. */
function free_name(base: string, taken: Set<string>): string {
  let name = base;
  for (let number = 1; taken.has(name); number++) name = `${base} ${number}`;
  taken.add(name);
  return name;
}

/** Whether `field` of `pivot` holds dates, as Excel offers a timeline only for a date field. */
function is_date_field(grid: Grid, pivot: PivotDefinition, field: number): boolean {
  const formats = storeEngine(grid.store)?.pivotAxisFormats({
    ...pivot,
    rows: [field],
    columns: [],
  });
  return numberFormatDateKind(formats?.rows[0]) === "date";
}

/**
 * Insert › Slicer or Insert › Timeline on a worksheet: the fields of the
 * PivotTable at the active cell (only its date fields for a timeline), each
 * checked one placed beside the PivotTable, cascading.
 */
export function insertSlicerPanel(grid: Grid, kind: SheetSlicer["kind"]): GridPanel {
  const title = kind === "slicer" ? "Insert Slicers" : "Insert Timelines";
  return {
    title,
    render(body) {
      const form = h("form", "sheetwrite-panel-form");
      const focus = focus_pivot(grid);
      const status = panelStatus();
      const fields = focus
        ? (storeEngine(grid.store)
            ?.getPivotFields(focus.sheet, focus.pivot.id)
            .filter(
              (field) => kind === "slicer" || is_date_field(grid, focus.pivot, field.index),
            ) ?? [])
        : [];
      const section = panelSection(focus?.pivot.name ?? title);
      for (const field of fields) {
        const { element, box } = panelCheckbox(field.header, false);
        box.value = String(field.index);
        section.appendChild(element);
      }
      form.appendChild(section);
      if (focus === null) status.textContent = "Select a cell in a PivotTable first.";
      else if (fields.length === 0) status.textContent = "This PivotTable has no field of dates.";
      const insert = panelSubmit("OK");
      insert.disabled = fields.length === 0;
      form.append(status, panelActions(insert));

      form.addEventListener("submit", (event) => {
        event.preventDefault();
        if (focus === null) return;
        const checked = [...form.querySelectorAll<HTMLInputElement>("input:checked")];
        if (checked.length === 0) {
          status.textContent = "Check the fields to filter by.";
          return;
        }
        const sheets = grid.store.getWorkbook().sheets;
        const placed = workbookSlicers(sheets).map(({ slicer }) => slicer);
        const names = new Set(placed.map((slicer) => slicer.name));
        const ids = new Set(placed.map((slicer) => slicer.id));
        // Beside the PivotTable, as Excel places new slicers over the cells to its right.
        const output = storeEngine(grid.store)
          ?.pivotOutputs(focus.sheet)
          .find((entry) => entry.id === focus.pivot.id)?.range;
        const top = output?.start.row ?? focus.pivot.anchor.row;
        const col = (output?.end.col ?? focus.pivot.anchor.col) + 2;
        const patches = checked.map((box, index) => {
          const field = Number(box.value);
          const header = fields.find((entry) => entry.index === field)?.header ?? title;
          const anchor: ChartAnchor = {
            row: top,
            col,
            offsetX: index * CASCADE,
            offsetY: index * CASCADE,
            ...NEW_SIZE[kind],
          };
          const id = free_name(`${kind}-${focus.pivot.id}-${field}`, ids);
          const name = free_name(header, names);
          const slicer: SheetSlicer = { kind, id, name, anchor, pivots: [focus.pivot.id], field };
          return { op: "setSlicer" as const, sheet: grid.getActiveSheet(), slicer };
        });
        const message = rejectionMessage(grid.applyTransaction({ patches }));
        if (message !== null) {
          status.textContent = message;
          return;
        }
        grid.openPanel(null);
      });
      body.appendChild(form);
      return () => {};
    },
  };
}

/**
 * Excel's Report Connections: the PivotTables that share the slicer's data
 * source, each checked one filtered by it.
 */
export function reportConnectionsPanel(grid: Grid, slicer: SheetSlicer): GridPanel {
  return {
    title: `Report Connections (${slicer.name})`,
    render(body) {
      const form = h("form", "sheetwrite-panel-form");
      const sheets = grid.store.getWorkbook().sheets;
      const source = JSON.stringify(slicerPivots(sheets, slicer)[0]?.pivot.source);
      const section = panelSection("PivotTables");
      for (const sheet of sheets) {
        for (const pivot of sheet.pivots ?? []) {
          // Excel connects a slicer only to PivotTables of its data source.
          if (source !== undefined && JSON.stringify(pivot.source) !== source) continue;
          const { element, box } = panelCheckbox(
            `${pivot.name} (${sheet.name})`,
            slicer.pivots.includes(pivot.id),
          );
          box.value = pivot.id;
          section.appendChild(element);
        }
      }
      const status = panelStatus();
      form.append(section, status, panelActions(panelSubmit("OK")));
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const pivots = [...form.querySelectorAll<HTMLInputElement>("input:checked")].map(
          (box) => box.value,
        );
        const owner = workbookSlicers(sheets).find((entry) => entry.slicer.id === slicer.id)?.sheet;
        if (owner === undefined) return;
        const patches = reportConnectionOps(sheets, owner, slicer, pivots);
        const message = rejectionMessage(grid.applyTransaction({ patches }));
        if (message !== null) {
          status.textContent = message;
          return;
        }
        grid.openPanel(null);
      });
      body.appendChild(form);
      return () => {};
    },
  };
}

/**
 * Excel's Filter Connections (PivotTable Analyze › Filter): the slicers and
 * timelines of the workbook that share the PivotTable's data source, each
 * checked one filtering it. OK connects or disconnects each changed one, as
 * its Report Connections would, in one transaction.
 */
export function filterConnectionsPanel(grid: Grid): GridPanel | null {
  const focus = focus_pivot(grid);
  if (focus === null) return null;
  const { pivot } = focus;
  return {
    title: `Filter Connections (${pivot.name})`,
    render(body) {
      const form = h("form", "sheetwrite-panel-form");
      const sheets = grid.store.getWorkbook().sheets;
      const source = JSON.stringify(pivot.source);
      const section = panelSection("Slicers and timelines");
      const listed: { slicer: SheetSlicer; owner: string; box: HTMLInputElement }[] = [];
      for (const { sheet, slicer } of workbookSlicers(sheets)) {
        // Excel connects a slicer only to PivotTables of its data source.
        const own = slicerPivots(sheets, slicer)[0]?.pivot.source;
        if (own !== undefined && JSON.stringify(own) !== source) continue;
        const sheet_name = sheets.find((candidate) => candidate.id === sheet)?.name ?? sheet;
        const { element, box } = panelCheckbox(
          `${slicer.name} (${sheet_name})`,
          slicer.pivots.includes(pivot.id),
        );
        section.appendChild(element);
        listed.push({ slicer, owner: sheet, box });
      }
      const status = panelStatus();
      form.append(section, status, panelActions(panelSubmit("OK")));
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        // Each slicer's ops read the PivotTable as the slicers before it left it.
        let current: readonly Sheet[] = sheets;
        const patches: DocumentOp[] = [];
        for (const { slicer, owner, box } of listed) {
          if (box.checked === slicer.pivots.includes(pivot.id)) continue;
          const pivots = box.checked
            ? [...slicer.pivots, pivot.id]
            : slicer.pivots.filter((id) => id !== pivot.id);
          const ops = reportConnectionOps(current, owner, slicer, pivots);
          patches.push(...ops);
          current = with_ops(current, ops);
        }
        const message = rejectionMessage(grid.applyTransaction({ patches }));
        if (message !== null) {
          status.textContent = message;
          return;
        }
        grid.openPanel(null);
      });
      body.appendChild(form);
      return () => {};
    },
  };
}

/** `sheets` with the PivotTables and slicers that `ops` set. */
function with_ops(sheets: readonly Sheet[], ops: readonly DocumentOp[]): readonly Sheet[] {
  return sheets.map((sheet) => {
    let next = sheet;
    for (const op of ops) {
      if (op.op === "setPivot" && op.sheet === sheet.id) {
        next = {
          ...next,
          pivots: next.pivots?.map((entry) => (entry.id === op.pivot.id ? op.pivot : entry)),
        };
      } else if (op.op === "setSlicer" && op.sheet === sheet.id) {
        next = {
          ...next,
          slicers: next.slicers?.map((entry) => (entry.id === op.slicer.id ? op.slicer : entry)),
        };
      }
    }
    return next;
  });
}

const NO_DATA_CHOICES: readonly { value: SlicerItemsWithNoData; label: string }[] = [
  { value: "dim", label: "Visually indicate items with no data" },
  { value: "hide", label: "Hide items with no data" },
  { value: "show", label: "Show items with no data as they are" },
];

/**
 * Excel's Slicer Settings: the slicer's name and caption, whether its header
 * shows, its sort order, and how it shows items with no data.
 */
export function slicerSettingsPanel(grid: Grid, slicer: SheetSlicer): GridPanel {
  return {
    title: "Slicer Settings",
    render(body) {
      const form = h("form", "sheetwrite-panel-form");
      const name = panelField("Name", panelTextInput(slicer.name), "slicerName");
      const caption = panelField("Caption", panelTextInput(slicer.caption ?? ""), "slicerCaption");
      const header = panelCheckbox("Display header", slicer.showHeader !== false);
      form.append(name.element, caption.element, header.element);

      const descending = panelCheckbox(
        "Descending (Z to A)",
        slicer.kind === "slicer" && slicer.descending === true,
      );
      const no_data = NO_DATA_CHOICES.map((choice) => {
        const option = panelCheckbox(
          choice.label,
          slicer.kind === "slicer" && (slicer.itemsWithNoData ?? "dim") === choice.value,
        );
        option.box.type = "radio";
        option.box.name = "itemsWithNoData";
        option.box.value = choice.value;
        return option.element;
      });
      if (slicer.kind === "slicer") {
        const sorting = panelSection("Item Sorting and Filtering");
        sorting.append(descending.element, ...no_data);
        form.appendChild(sorting);
      }
      const status = panelStatus();
      form.append(status, panelActions(panelSubmit("OK")));
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const owner = workbookSlicers(grid.store.getWorkbook().sheets).find(
          (entry) => entry.slicer.id === slicer.id,
        );
        if (owner === undefined) return;
        const text = caption.control.value.trim();
        const changed: SheetSlicer = {
          ...owner.slicer,
          name: name.control.value.trim() || owner.slicer.name,
          showHeader: header.box.checked,
        };
        // An empty caption shows the field's name, as Excel's does.
        if (text === "") delete changed.caption;
        else changed.caption = text;
        if (changed.kind === "slicer") {
          changed.descending = descending.box.checked;
          const picked = form.querySelector<HTMLInputElement>(
            "input[name=itemsWithNoData]:checked",
          );
          changed.itemsWithNoData = (picked?.value ?? "dim") as SlicerItemsWithNoData;
        }
        const result = grid.setSlicer(changed, owner.sheet);
        const message = rejectionMessage(result);
        if (message !== null) {
          status.textContent = message;
          return;
        }
        grid.openPanel(null);
      });
      body.appendChild(form);
      return () => {};
    },
  };
}
