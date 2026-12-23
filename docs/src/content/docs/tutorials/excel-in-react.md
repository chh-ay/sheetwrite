---
title: Excel in React
description: Open an XLSX table, edit it in React, and download the current workbook.
order: 20
icon: framework-react
---

```tsx prelude="react" partial="adapter element from the complete component in Full setup"
import type { RefObject } from "react";

function ExcelGrid({ input, grid }: {
  input: { workbook: Workbook; data: ColumnarData };
  grid: RefObject<Grid | null>;
}) {
  return <SheetwriteGrid {...input} height={420}
    onReady={({ grid: ready }) => { grid.current = ready; }} />;
}
```

<div class="sw-grid-result" data-caption="Result: imported rows after opening a workbook whose first row is Item, Amount">

| Tea | 12 |
| --- | --- |
| Coffee | 18 |

</div>

The source file has headers `Item`, `Amount`, then rows `Tea, 12` and `Coffee, 18`. The headers become column keys, not data cells. Edit a value, then save the current workbook.

[Try it live → React example](/react/)

<details>
<summary>Full setup</summary>

Install in an existing React application:

```sh verify
npm install @sheetwrite/react @sheetwrite/core @sheetwrite/xlsx
```

Save this as `ExcelTable.tsx` and render it from your application.

```tsx compile
"use client";
import { useEffect, useRef, useState } from "react";
import { SheetwriteGrid } from "@sheetwrite/react";
import "@sheetwrite/react/styles.css";
import {
  fromXlsxTable, toXlsxWorkbook, downloadBytes, isSheetwriteError,
  type ColumnarData, type Workbook, type Grid, type XlsxWorkbookOptions, type XlsxWorkbookWarning,
  initSheetwrite,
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

export default function ExcelTable() {
  const [input, setInput] = useState(() => ({
    workbook: workbookFor(initialData), data: initialData,
  }));
  const grid = useRef<Grid | null>(null);
  const controller = useRef<AbortController | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    controller.current = new AbortController();
    return () => { controller.current?.abort(); grid.current = null; };
  }, []);
  const options = (): XlsxWorkbookOptions => ({
    signal: controller.current?.signal, maxCells: 100_000,
    resourceLimits: { maxInputBytes: 8 * 1024 * 1024 },
    onWarning: (warning) => setError(warning.message),
  });
  async function open(file: File) {
    setBusy(true); setError("");
    try {
      if (file.size > 8 * 1024 * 1024) throw new Error("File exceeds 8 MiB");
      await initSheetwrite({ addons: [xlsxAddon()] });
      const data = await fromXlsxTable(await file.arrayBuffer(), options());
      if (controller.current?.signal.aborted) return;
      grid.current = null;
      setInput({ workbook: workbookFor(data), data });
    } catch (error) {
      if (!controller.current?.signal.aborted) setError(message(error));
    } finally {
      if (!controller.current?.signal.aborted) setBusy(false);
    }
  }
  async function save() {
    const current = grid.current;
    if (!current) return;
    setBusy(true); setError("");
    try {
      await initSheetwrite({ addons: [xlsxAddon()] });
      const warnings: XlsxWorkbookWarning[] = [];
      const base = options();
      const bytes = await toXlsxWorkbook(current, {
        ...base, onWarning: (warning) => { warnings.push(warning); base.onWarning?.(warning); },
      });
      // A save that loses what the opened file held asks first, as Excel does
      if (!(await current.confirmXlsxExport(warnings))) return;
      if (!controller.current?.signal.aborted) downloadBytes(bytes, "sales.xlsx", mime);
    } catch (error) {
      if (!controller.current?.signal.aborted) setError(message(error));
    } finally {
      if (!controller.current?.signal.aborted) setBusy(false);
    }
  }
  return <>
    <input type="file" accept=".xlsx" disabled={busy} onChange={(event) => {
      const file = event.currentTarget.files?.[0];
      if (file) void open(file);
      event.currentTarget.value = "";
    }} />
    <button disabled={busy} onClick={() => void save()}>Save XLSX</button>
    <p role="status">{error}</p>
    <SheetwriteGrid {...input} height={420}
      onReady={({ grid: ready }) => { grid.current = ready; }}
      onInitializationError={(event) => setError(message(event))} />
  </>;
}
```

</details>

## Readiness and cleanup

The component loads the WebAssembly engine once it is in the page and destroys its Grid on unmount. Use the grid that `onReady` passes, not one you held before it was ready. Import replaces the workbook and data together. This creates a new Grid, and `onReady` passes the new one. Do not call `grid.destroy()` on a Grid the component created.

React clears your reference to the grid in effect cleanup. Remove your own subscriptions and persistence coordinators before attaching them to the new grid. This example attaches none. File controls are disabled during conversion, and unmount aborts an import or export in progress.

Use a client component in Next.js. Import the adapter stylesheet once. Pass the same `workbook` and `data` objects between imports so other renders do not reset edits.

## Options and limits

| Choice | Behavior |
| --- | --- |
| Import | `fromXlsxTable` reads only the first sheet. Its first row supplies headers. Formula source and workbook formatting are not preserved by table import. |
| Save | `toXlsxWorkbook` saves the current Grid as a workbook, not only its visible viewport. |
| Budget | This example accepts 100,000 cells and at most 8 MiB of input. The default XLSX limits still cap ZIP entries, decompressed bytes, XML depth and other resources. |
| Cancel | Unmount aborts work between the steps of an import or export. A step that has started finishes first. |

Import builds the full result in memory. The Blob workbook importer avoids an initial full-file buffer, but still returns the whole snapshot in memory, so it cannot read files of any size. Use [workbook interchange](/docs/import-export/xlsx-export/#workbook-interchange) instead of table import when you must retain sheets, formulas, styles and kept parts. Show its `onWarning` messages when the user must know what a file loses. Resource failures are `XlsxResourceError` values and also satisfy `isSheetwriteError`.

See [grid lifecycle](/docs/frameworks/lifecycle/) and the [React adapter](/docs/frameworks/react/).
