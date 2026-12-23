---
title: Spreadsheet app with a ribbon
description: Build a full spreadsheet app with a ribbon, formula bar, sheet tabs and buttons to open and save XLSX files, and tear it down cleanly.
menu: Spreadsheet app with the ribbon
order: 60
icon: laptop
---

```ts prelude="core" partial="host, workbook and data are declared in Full setup"
import { createSpreadsheetShell } from "@sheetwrite/core/shell";

const shell = createSpreadsheetShell(host, {
  ribbon: true,
  grid: { workbook, data },
});
```

<div class="sw-grid-result" data-caption="Result: Sales cells below the Home ribbon, with a formula bar above and sheet tabs below">

| Tea | 12 |
| --- | --- |
| Coffee | 18 |

</div>

Select B1 and pick a format in the Number Format box (Home › Number Format). The value stays `12`; the selected format changes its display. Save XLSX writes the current workbook, including supported styles and formula source.

[Try it live → Spreadsheet showcase](/showcases/spreadsheet/)

<details>
<summary>Full setup</summary>

Use a browser TypeScript entry in a Vite application:

```sh verify
npm install @sheetwrite/core @sheetwrite/xlsx @sheetwrite/charts
```

```ts compile
import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";
import { createSpreadsheetShell } from "@sheetwrite/core/shell";
import "@sheetwrite/core/styles.css";
import "@sheetwrite/core/shell.css";
import {
  fromXlsxTable, toXlsxWorkbook, downloadBytes, isSheetwriteError,
  type ColumnarData, type Workbook, type Grid, type XlsxWorkbookOptions, type XlsxWorkbookWarning,
} from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

const initialData: ColumnarData = {
  rowCount: 2, columns: { Item: ["Tea", "Coffee"], Amount: [12, 18] },
};
function workbookFor(data: ColumnarData): Workbook {
  return { activeSheet: "sales", sheets: [{
    id: "sales", name: "Sales", rowCount: data.rowCount,
    columns: Object.keys(data.columns).map((key) => ({
      key, header: key, width: 160,
      type: typeof data.columns[key]?.[0] === "number" ? "number" : "text",
    })),
  }] };
}
const message = (error: unknown) => isSheetwriteError(error)
  ? `${error.code}: ${error.message}` : String(error);
const mime = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

export async function mountExcel(host: HTMLElement) {
  await initSheetwrite({ addons: [chartsAddon(), xlsxAddon()] });
  const controller = new AbortController();
  const controls = document.createElement("div");
  const picker = document.createElement("input");
  picker.type = "file"; picker.accept = ".xlsx";
  const save = document.createElement("button");
  save.textContent = "Save XLSX";
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  controls.append(picker, save, status);
  host.before(controls);
  host.style.height = "480px";
  let shell = createSpreadsheetShell(host, {
    ribbon: true,
    grid: { workbook: workbookFor(initialData), data: initialData },
  });
  const options = (): XlsxWorkbookOptions => ({
    signal: controller.signal, maxCells: 100_000,
    resourceLimits: { maxInputBytes: 8 * 1024 * 1024 },
    onWarning: (warning) => { status.textContent = warning.message; },
  });
  async function run(action: () => Promise<void>) {
    picker.disabled = save.disabled = true; status.textContent = "";
    try { await action(); }
    catch (error) {
      if (!controller.signal.aborted) status.textContent = message(error);
    } finally {
      if (!controller.signal.aborted) picker.disabled = save.disabled = false;
    }
  }
  picker.onchange = () => {
    const file = picker.files?.[0]; picker.value = "";
    if (!file) return;
    void run(async () => {
      if (file.size > 8 * 1024 * 1024) throw new Error("File exceeds 8 MiB");
      const data = await fromXlsxTable(await file.arrayBuffer(), options());
      if (controller.signal.aborted) return;
      shell.destroy();
      shell = createSpreadsheetShell(host, {
        ribbon: true, grid: { workbook: workbookFor(data), data },
      });
    });
  };
  save.onclick = () => void run(async () => {
    const warnings: XlsxWorkbookWarning[] = [];
    const base = options();
    const bytes = await toXlsxWorkbook(shell.grid, {
      ...base, onWarning: (warning) => { warnings.push(warning); base.onWarning?.(warning); },
    });
    // A save that loses what the opened file held asks first, as Excel does
    if (!(await shell.grid.confirmXlsxExport(warnings)) || controller.signal.aborted) return;
    downloadBytes(bytes, "sales.xlsx", mime);
  });
  return () => {
    controller.abort(); picker.onchange = null; save.onclick = null;
    shell.destroy(); controls.remove();
  };
}

const host = document.createElement("div");
document.body.append(host);
try {
  const dispose = await mountExcel(host);
  window.addEventListener("pagehide", dispose, { once: true });
} catch (error) { host.textContent = message(error); }
```

</details>

## Shell ownership

The shell (`createSpreadsheetShell`) owns one Grid and its ribbon, name box, formula bar, sheet tabs and status bar. Import `@sheetwrite/core/shell.css` after `styles.css`: it lays out the ribbon, formula bar and sheet tabs around the grid. Give the element you pass a real size. Call `shell.destroy()` when the view leaves; it destroys its Grid, ribbon, formula bar and tabs and is safe to call twice. Do not also turn on the Grid's built-in ribbon with `config.ribbon`.

The file buttons are yours. A successful table import destroys the old shell and starts a new one. This also resets undo history and sheet selection. Parse failure leaves the old shell intact. On teardown, abort work before destroying the shell so a late conversion cannot recreate it.

## Ribbon behavior

| Choice | Effect |
| --- | --- |
| `ribbon: true` | Shows Home, Insert, Formulas, Data and View instead of the toolbar, plus File and Review when their commands are on. Both render the same commands. |
| `ribbon: { mode: "auto" }` | Uses the compact, one-row ribbon while the element is narrower than 768 px. The **Compact** button switches layout at any time. |
| Narrow element | Labels shrink and groups fold into popup controls. |
| Double-click a tab | Minimizes the ribbon to its tab row. |
| Read-only Grid | Editing commands disable; view commands remain available. |
| Your own commands | Read `shell.grid.getCommandState(...)` and subscribe to `command-state-change`; do not derive availability from CSS. |

The ribbon loads as a separate chunk. The shell reserves its height while loading and ignores a late chunk after destruction. A failed load falls back to the toolbar, which shows the same commands, and still reports an unhandled promise rejection; the file-handler `try/catch` does not catch that asynchronous load failure. Keep chunk URLs available after deployment.

XLSX column, bar, line, area, pie, doughnut, scatter and radar charts import as editable charts, and **Insert › Chart** adds one; see [Charts](/docs/features/analysis/charts/). Charts draw only when `chartsAddon()` from `@sheetwrite/charts` is installed, as in the setup above; without it, the grid draws an empty frame with the chart title. Other chart types stay kept parts and cannot be edited.

## Options and limits

| Choice | Behavior |
| --- | --- |
| Import | `fromXlsxTable` reads only the first sheet. Its first row supplies headers. Formula source and workbook formatting are not preserved by table import. |
| Save | `toXlsxWorkbook` saves the current Grid as a workbook, not only its visible viewport. |
| Budget | This example accepts 100,000 cells and at most 8 MiB of input. The default XLSX limits still cap ZIP entries, decompressed bytes, XML depth and other resources. |
| Cancel | The disposer that `mountExcel` returns aborts work between the steps of an import or export. A step that has started finishes first. |

Import builds the full result in memory. The Blob workbook importer avoids an initial full-file buffer, but still returns the whole snapshot in memory, so it cannot read files of any size. Use [workbook interchange](/docs/import-export/xlsx-export/#workbook-interchange) instead of table import when you must retain sheets, formulas, styles and kept parts. Show its `onWarning` messages when the user must know what a file loses. Resource failures are `XlsxResourceError` values and also satisfy `isSheetwriteError`.

See [toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/) and [shell API](/docs/api/core-shell/).
