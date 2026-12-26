/** @jsxImportSource react */
import { chartsAddon } from "@sheetwrite/charts";
import {
  downloadBytes,
  fromXlsxWorkbook,
  fromXlsxWorkbookFile,
  type Grid,
  initSheetwrite,
  isSheetwriteError,
  type SheetId,
  type Theme,
  toXlsxWorkbook,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { SheetwriteGrid } from "@sheetwrite/react";
import { xlsxAddon } from "@sheetwrite/xlsx";
import { use, useEffect, useMemo, useState } from "react";

import { focusSheet } from "../fit-sheet.js";
import { openedNote, refusedNote, savedNote } from "./notes.js";
import { Pages } from "./Pages.js";
import { FILE_NAME, fillSheets, fitSheets, roomy, workbook } from "./trip.js";

// Excel files are an add-on, and so are the charts and pivot tables in them.
const ready = initSheetwrite({ addons: [xlsxAddon(), chartsAddon(), pivotsAddon()] });
const config = { toolbar: false, freezeBars: false };
const XLSX = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

export function Lisbon({ theme }: { theme?: Partial<Theme> }) {
  use(ready);
  const [grid, setGrid] = useState<Grid | null>(null);
  const [name, setName] = useState(FILE_NAME);
  const [note, setNote] = useState("");
  const [isBusy, setBusy] = useState(false);
  const shown = useMemo(() => roomy(theme), [theme]);

  useEffect(() => {
    if (!grid) return;
    fillSheets(grid);
    fitSheets(grid);
  }, [grid]);

  /** Shows a file instead of the workbook. A file that can't be read changes nothing. */
  async function open(file: File) {
    if (!grid) return;
    setBusy(true);
    const warnings: XlsxWorkbookWarning[] = [];
    try {
      const snapshot = await fromXlsxWorkbookFile(file, {
        onWarning: (warning) => warnings.push(warning),
      });
      await grid.importWorkbook(snapshot);
      setName(file.name);
      setNote(openedNote(snapshot, warnings));
    } catch (error) {
      if (!isSheetwriteError(error)) throw error;
      setNote(refusedNote(file.name, error.code));
    } finally {
      setBusy(false);
    }
    focusSheet();
  }

  /** Writes the workbook, reads the file again to compare the two, and hands it over. */
  async function save() {
    if (!grid) return;
    setBusy(true);
    const warnings: XlsxWorkbookWarning[] = [];
    try {
      const bytes = await toXlsxWorkbook(grid, {
        onWarning: (warning) => warnings.push(warning),
      });
      if (!(await grid.confirmXlsxExport(warnings))) return;
      const again = await fromXlsxWorkbook(bytes);
      downloadBytes(bytes, name, XLSX);
      setNote(savedNote(grid.exportSnapshot(), again, { bytes: bytes.byteLength, warnings }));
    } finally {
      setBusy(false);
    }
    focusSheet();
  }

  function show(sheet: SheetId) {
    grid?.setActiveSheet(sheet);
    focusSheet();
  }

  return (
    <>
      <Pages
        grid={grid}
        name={name}
        note={note}
        isBusy={isBusy}
        onOpen={open}
        onSave={save}
        onSheet={show}
      />
      <main>
        <SheetwriteGrid ref={setGrid} workbook={workbook} theme={shown} config={config} fill />
      </main>
    </>
  );
}
