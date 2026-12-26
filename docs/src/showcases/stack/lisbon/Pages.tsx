/** @jsxImportSource react */
import type { Grid, Sheet, SheetId } from "@sheetwrite/core";
import { type DragEvent, useEffect, useState } from "react";

import { SmallPage } from "./SmallPage.js";

/** So many sheets have a small page; the grid's own tabs have them all. */
const MOST_PAGES = 4;

/** The file with what can be done with it, and its first sheets as small pages. */
export function Pages(props: {
  grid: Grid | null;
  name: string;
  note: string;
  isBusy: boolean;
  onOpen: (file: File) => void;
  onSave: () => void;
  onSheet: (sheet: SheetId) => void;
}) {
  const { grid, name, note, isBusy, onOpen, onSave, onSheet } = props;
  const [sheets, setSheets] = useState<readonly Sheet[]>([]);
  const [active, setActive] = useState<SheetId>();
  const [version, setVersion] = useState(0);

  useEffect(() => {
    if (!grid) return;
    const read = () => {
      const { sheets: all } = grid.store.getWorkbook();
      setSheets(all.filter(({ visibility = "visible" }) => visibility === "visible"));
      setActive(grid.getActiveSheet());
      setVersion((before) => before + 1);
    };
    read();
    const stops = [grid.on("change", read), grid.on("active-sheet", read)];
    return () => stops.forEach((stop) => stop());
    // An opened file is another workbook in the same grid.
  }, [grid, name, note]);

  function drop(event: DragEvent) {
    event.preventDefault();
    const [file] = event.dataTransfer.files;
    if (file && !isBusy) onOpen(file);
  }

  return (
    <div className="lisbon" onDragOver={(event) => event.preventDefault()} onDrop={drop}>
      <div className="lisbon__file">
        <h2 title={name}>
          <Paper />
          <span>{name}</span>
        </h2>
        <label>
          Open your file
          <input
            accept=".xlsx"
            disabled={isBusy}
            onChange={({ currentTarget }) => {
              const [file] = currentTarget.files ?? [];
              if (file) onOpen(file);
              // The same file can be chosen again.
              currentTarget.value = "";
            }}
            type="file"
          />
        </label>
        <button disabled={isBusy} onClick={onSave} type="button">
          Save as .xlsx
        </button>
        <p role="status">{note}</p>
      </div>
      <div className="lisbon__pages">
        {grid &&
          sheets.slice(0, MOST_PAGES).map((sheet) => (
            <button
              aria-pressed={sheet.id === active}
              key={sheet.id}
              onClick={() => onSheet(sheet.id)}
              type="button"
            >
              <span>{sheet.name}</span>
              <SmallPage grid={grid} sheet={sheet} version={version} />
            </button>
          ))}
      </div>
    </div>
  );
}

/** A sheet of paper with the site's grid on it. */
function Paper() {
  return (
    <svg aria-hidden="true" viewBox="0 0 56 68">
      <path className="lisbon__paper" d="M4 2h34l14 14v50H4z" />
      <path className="lisbon__corner" d="M38 2v14h14z" />
      <rect className="lisbon__sign" height={28} rx={5} width={28} x={14} y={27} />
      <path className="lisbon__lines" d="M14 35.5h28M22.5 27v28M32 35.5v19.5M22.5 45h19.5" />
    </svg>
  );
}
