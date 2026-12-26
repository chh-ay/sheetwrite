/**
 * "They bring their Excel file": a sample workbook, or the reader's own file,
 * opened in the page and saved again as .xlsx.
 */
import { chartsAddon } from "@sheetwrite/charts";
import {
  createGrid,
  downloadBytes,
  fromXlsxWorkbookFile,
  type Grid,
  initSheetwrite,
  type SheetSnapshot,
  type Theme,
  toXlsxWorkbook,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";

import { installXlsx } from "../lib/addons.js";
import {
  count,
  followInBar,
  onThemeChange,
  pageColumns,
  pageGridTheme,
  pageUnit,
  part,
  scrollsWhenEntered,
} from "./page-sheet.js";

const SAMPLE_NAME = "bakery-2027.xlsx";
const SAMPLE_URL = `/home/${SAMPLE_NAME}`;
/** Our file fills its place and has nothing to scroll. */
const SAMPLE_ROWS = 22;
const READER_ROWS = 100;
const SAMPLE_ROW_PX = 32;
const READER_ROW_PX = 24;
const READER_HEADER_PX = 32;
/** The chart is no wider than its title. */
const MOST_CHART_COLUMNS = 11;
const XLSX_TYPE = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

interface OpenedFile {
  readonly grid: Grid;
  readonly name: string;
  /**
   * Our sample is made for this page: its columns and rows are the page's, so
   * it needs no letters of its own. A reader's file keeps its sizes, and lies
   * on white paper: such files name black for their text.
   */
  readonly isSample: boolean;
}

const counted = (amount: number, word: string): string =>
  `${count(amount)} ${word}${amount === 1 ? "" : "s"}`;

function count_formulas(sheets: readonly SheetSnapshot[]): number {
  let total = 0;
  for (const sheet of sheets) {
    for (const block of sheet.cells) {
      for (const { value } of block.cells) if (value.kind === "formula") total++;
    }
  }
  return total;
}

async function fetch_sample(): Promise<Blob> {
  const response = await fetch(SAMPLE_URL);
  if (!response.ok) throw new Error(`the server answered ${response.status}`);
  return response.blob();
}

/** The theme before the grid's zoom, which makes all of it as large as the page. */
function file_theme(section: HTMLElement, is_sample: boolean): Partial<Theme> {
  const is_dark = document.documentElement.dataset.theme === "dark";
  return {
    ...pageGridTheme({ night: is_dark && !is_sample }),
    font: "15px Archivo, system-ui, sans-serif",
    rowHeaderWidth: pageColumns(section.clientWidth).gutter / pageUnit(),
    headerHeight: is_sample ? 0 : READER_HEADER_PX,
    rowHeight: is_sample ? SAMPLE_ROW_PX : READER_ROW_PX,
  };
}

/** Gives the sample's columns the width of the page's, and its chart as many of them as the page shows whole. */
function fit_sample(grid: Grid, section: HTMLElement): void {
  const [sheet] = grid.exportSnapshot().sheets;
  if (sheet === undefined) return;
  const { column, whole } = pageColumns(section.clientWidth);
  const width = column / pageUnit();
  const chart = sheet.charts?.[0];
  grid.applyRemoteOperations([
    ...sheet.columns.map((_, col) => ({
      op: "setColumn" as const,
      sheet: sheet.id,
      col,
      patch: { width },
    })),
    ...(chart
      ? [
          {
            op: "setChart" as const,
            sheet: sheet.id,
            chart: {
              ...chart,
              anchor: { ...chart.anchor, width: Math.min(MOST_CHART_COLUMNS, whole) * width },
            },
          },
        ]
      : []),
  ]);
}

function fit({ grid, isSample: is_sample }: OpenedFile, section: HTMLElement): void {
  const paper = part<HTMLElement>(section, ".opened");
  // The first class names the page's colors anew from the light ones that the second brings.
  for (const name of ["sw-home-colors", "sw-light"]) paper.classList.toggle(name, !is_sample);
  grid.replaceTheme(file_theme(section, is_sample));
  grid.setZoom(pageUnit());
  if (is_sample) fit_sample(grid, section);
}

/** Writes into the strip above the sheet what the file holds, and what of it was lost. */
function describe(
  section: HTMLElement,
  { grid, name }: OpenedFile,
  took: number,
  warnings: readonly XlsxWorkbookWarning[],
): void {
  const say = (field: string, text: string): void => {
    part(section, `[data-${field}]`).textContent = text;
  };
  const { sheets } = grid.exportSnapshot();
  const charts = sheets.reduce((total, sheet) => total + (sheet.charts?.length ?? 0), 0);
  say("name", name);
  say("time", `${Math.round(took)} ms`);
  say("sheets", counted(sheets.length, "sheet"));
  say("formulas", counted(count_formulas(sheets), "formula"));
  say("charts", counted(charts, "chart"));
  const [first_loss] = warnings;
  const introduction = warnings.length === 1 ? ":" : ", such as:";
  say("lost", first_loss ? `${counted(warnings.length, "part")} lost${introduction}` : "Nothing");
  // The first loss stands there by name, and all of them on pointing at the cell.
  say("lost-what", first_loss?.message ?? "was lost");
  const lost_cell = part<HTMLElement>(section, "[data-lost-cell]");
  lost_cell.toggleAttribute("data-lossy", first_loss !== undefined);
  lost_cell.title = warnings.map(({ message }) => message).join("\n");
}

function follow_drops(section: HTMLElement, open: (file: File) => void): void {
  for (const type of ["dragenter", "dragover"] as const) {
    section.addEventListener(type, (event) => {
      event.preventDefault();
      section.toggleAttribute("data-over", true);
    });
  }
  section.addEventListener("dragleave", ({ relatedTarget: entered }) => {
    if (!(entered instanceof Node && section.contains(entered))) {
      section.toggleAttribute("data-over", false);
    }
  });
  section.addEventListener("drop", (event) => {
    event.preventDefault();
    section.toggleAttribute("data-over", false);
    const dropped = event.dataTransfer?.files[0];
    if (dropped) open(dropped);
  });
}

export async function startExcelFile(section: HTMLElement): Promise<void> {
  await initSheetwrite({ addons: [pivotsAddon(), chartsAddon()] });
  await installXlsx();
  const host = part<HTMLElement>(section, "#opened");
  const input = part<HTMLInputElement>(section, "[data-file]");
  let opened: OpenedFile | undefined;
  let last_request = new AbortController();
  scrollsWhenEntered(host);

  async function open(source: Blob | Promise<Blob>, name: string, is_sample = false) {
    last_request.abort();
    last_request = new AbortController();
    const { signal } = last_request;
    section.toggleAttribute("data-waiting", true);
    const warnings: XlsxWorkbookWarning[] = [];
    try {
      const file = await source;
      const start = performance.now();
      const snapshot = await fromXlsxWorkbookFile(file, {
        onWarning: (warning) => warnings.push(warning),
      });
      // The reader chose another file while this one was on its way.
      if (signal.aborted) return;
      const least_rows = is_sample ? SAMPLE_ROWS : READER_ROWS;
      // A short file ends after its last row; Excel's sheet goes on. These rows stay empty, also when saved.
      const sheets = snapshot.sheets.map((sheet) => ({
        ...sheet,
        rowCount: Math.max(sheet.rowCount, least_rows),
      }));
      opened?.grid.destroy();
      opened = undefined;
      const grid = await createGrid(host, {
        snapshot: { ...snapshot, sheets },
        signal,
        theme: file_theme(section, is_sample),
        config: { tabs: true, toolbar: false, freezeBars: false },
      });
      opened = { grid, name, isSample: is_sample };
      fit(opened, section);
      const took = performance.now() - start;
      followInBar(grid, host);
      describe(section, opened, took, warnings);
      section.toggleAttribute("data-failed", false);
    } catch (error) {
      if (signal.aborted) return;
      const reason = error instanceof Error ? error.message : String(error);
      part(section, "[data-name]").textContent = `${name} could not be opened: ${reason}`;
      section.toggleAttribute("data-failed", true);
    }
    section.toggleAttribute("data-waiting", false);
  }

  input.addEventListener("change", () => {
    const chosen = input.files?.[0];
    if (chosen) void open(chosen, chosen.name);
  });
  follow_drops(section, (file) => void open(file, file.name));
  part(section, "[data-save]").addEventListener("click", async () => {
    if (opened === undefined) return;
    const { grid, name } = opened;
    const bytes = await toXlsxWorkbook(grid);
    downloadBytes(bytes, name.replace(/(\.\w+)?$/, "-from-sheetwrite.xlsx"), XLSX_TYPE);
  });
  await open(fetch_sample(), SAMPLE_NAME, true);

  const refit = (): void => {
    if (opened) fit(opened, section);
  };
  onThemeChange(refit);
  let last_width = section.clientWidth;
  new ResizeObserver(() => {
    if (section.clientWidth === last_width) return;
    last_width = section.clientWidth;
    refit();
  }).observe(section);
}
