// The interoperability demo's engine: the exchange workbook and every import,
// export and limit the panel and the labs run. Loaded once the workbook comes
// near the viewport (InteropStage.tsx); it writes the page's shared state
// (state.ts).
import "@sheetwrite/core/styles.css";
import "@sheetwrite/core/shell.css";
import { errorText } from "@docs/lib/errors.js";
import { observeSiteTheme } from "@docs/lib/site-theme.js";
import {
  createGrid,
  createGridFromSnapshot,
  type CsvReadReport,
  downloadBytes,
  type Grid,
  type GridOptions,
  initSheetwrite,
  openCsv,
  type Problem,
  type SheetwriteStore,
  type Theme,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import {
  createFormulaBar,
  createNameBox,
  createSelectionStatus,
  type ShellPiece,
} from "@sheetwrite/core/shell";

import { frameOnStart } from "../lib/first-view.js";
import {
  ADVERSARIAL_FIXTURES,
  type InteropFixture,
  POSITIVE_FIXTURES,
} from "../scenarios/interop-fixtures.js";
import {
  abortedImport,
  BULK_SALES_ROWS,
  createBulkSalesCsv,
  createInjectionSnapshot,
  createInteropSnapshot,
  csvOfActiveSheet,
  delimitedCeilingDemo,
  expectRejection,
  exportWorkbook,
  fetchFixtureBytes,
  importWorkbook,
  INTEROP_ANALYSIS_SHEET,
  INTEROP_ASSUMPTIONS_SHEET,
  probeXlsxRegistration,
  roundTripWorkbook,
  sha256Hex,
  tsvOfSelection,
} from "../scenarios/interoperability.js";
import {
  type AnalyticalReadout,
  setAbortReport,
  setAttacksRunAt,
  setBulkReport,
  setCellCapReport,
  setCsvCapReport,
  setCsvPreview,
  setDigests,
  setFileReport,
  setFixtureLoad,
  setGridReady,
  setModelChange,
  setModelReadout,
  setPasteError,
  setProbe,
  setRejections,
  setRoundTrip,
  setSourceLabel,
  setStatus,
  setTsvPreview,
  setWarningLog,
  STARTING_SOURCE_LABEL,
} from "./state.js";

declare global {
  interface Window {
    __sheetwriteInteropGrid?: Grid;
  }
}

const XLSX_MIME = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/** Canvas colors come from the stage's shared demo tokens, which follow the page theme. */
const CANVAS_THEME: Partial<Theme> = { rowHeight: 36 };

type WorkbenchSource =
  | { kind: "snapshot"; label: string; snapshot: WorkbookSnapshot }
  /** A CSV or TSV file; the mount owns its workbook. */
  | { kind: "csv"; label: string; workbook: SheetwriteStore };

interface MountedCsv {
  readonly report: CsvReadReport;
  readonly problems: readonly Problem[];
  readonly rows: number;
  readonly ms: number;
}

function describe_error(error: unknown): string {
  return error instanceof Error ? `${error.name}: ${error.message}` : String(error);
}

function model_number(grid: Grid, sheet: string, row: number, col: number): number | null {
  const resolved = grid.store.getCell({ sheet, row, col }).resolved;
  return typeof resolved === "number" && Number.isFinite(resolved) ? resolved : null;
}

function read_analytical_model(grid: Grid): AnalyticalReadout | null {
  const sheets = new Set(grid.store.getWorkbook().sheets.map((sheet) => sheet.id));
  if (!sheets.has(INTEROP_ASSUMPTIONS_SHEET) || !sheets.has(INTEROP_ANALYSIS_SHEET)) {
    return null;
  }
  const spill_anchor = { sheet: INTEROP_ANALYSIS_SHEET, row: 0, col: 4 };
  const spill = Array.from({ length: 6 }, (_, row) => {
    const address = { ...spill_anchor, row };
    const owner = grid.store.getSpillAnchor(address);
    return owner?.sheet === spill_anchor.sheet &&
      owner.row === spill_anchor.row &&
      owner.col === spill_anchor.col
      ? model_number(grid, address.sheet, address.row, address.col)
      : null;
  });
  return {
    selectedRate: model_number(grid, INTEROP_ASSUMPTIONS_SHEET, 1, 1),
    payment: model_number(grid, INTEROP_ANALYSIS_SHEET, 0, 3),
    statistical: model_number(grid, INTEROP_ANALYSIS_SHEET, 1, 3),
    letResult: model_number(grid, INTEROP_ANALYSIS_SHEET, 2, 3),
    npv: model_number(grid, INTEROP_ANALYSIS_SHEET, 3, 3),
    irr: model_number(grid, INTEROP_ANALYSIS_SHEET, 4, 3),
    scheduleEnd: model_number(grid, INTEROP_ANALYSIS_SHEET, 4, 0),
    spill,
  };
}

function changed_analytical_results(
  previous: AnalyticalReadout,
  next: AnalyticalReadout,
): readonly string[] {
  const changed = [
    ["Payment", previous.payment, next.payment],
    ["NPV", previous.npv, next.npv],
    ["IRR", previous.irr, next.irr],
    ["STDEV.S", previous.statistical, next.statistical],
    ["LET", previous.letResult, next.letResult],
    ["Date schedule", previous.scheduleEnd, next.scheduleEnd],
  ] as const;
  const labels: string[] = changed
    .filter(([, before, after]) => !Object.is(before, after))
    .map(([label]) => label);
  if (previous.spill.some((value, index) => !Object.is(value, next.spill[index]))) {
    labels.push("Spill");
  }
  return labels;
}

/** Hosts the engine mounts into: the grid, its formula row and its status row. */
export interface InteropHosts {
  readonly grid: HTMLElement;
  readonly formulaRow: HTMLElement;
  readonly statusRow: HTMLElement;
}

export interface InteropEngine {
  handleDownload(): Promise<void>;
  handleRoundTrip(): Promise<void>;
  handleModelInput(row: number, col: number, value: number, label: string): void;
  handleFile(file: File | null): Promise<void>;
  handleBulkImport(): Promise<void>;
  handleFixtureLoad(fixture: InteropFixture): Promise<void>;
  /** Every hostile package, the aborted signal and both cell ceilings, in order. */
  runAllAttacks(): Promise<void>;
  handleCsvExport(): Promise<void>;
  handleCsvDownload(): Promise<void>;
  handleTsvExport(): Promise<void>;
  handlePasteImport(text: string): Promise<void>;
  /** The formula-injection probe: a literal formula-like text cell in the grid. */
  loadInjectionProbe(): void;
  resetWorkbench(): void;
  dispose(): void;
}

/** Starts the exchange workbook in its hosts and hashes the committed fixtures. */
export function createInteropEngine(hosts: InteropHosts): InteropEngine {
  const bytes_cache = new Map<string, Uint8Array>();
  let probed = false;
  let grid: Grid | null = null;
  let unmount: (() => void) | null = null;
  let disposed = false;
  let generation = 0;

  const fixture_bytes = async (fixture: InteropFixture): Promise<Uint8Array> => {
    const cached = bytes_cache.get(fixture.file);
    if (cached) return cached;
    const bytes = await fetchFixtureBytes(fixture);
    bytes_cache.set(fixture.file, bytes);
    return bytes;
  };

  /** Mounts one grid generation for `source`, replacing the one before. */
  const mount = (source: WorkbenchSource) => {
    unmount?.();
    unmount = null;
    const current = ++generation;
    setSourceLabel(source.label);
    setGridReady(false);
    let mounted: Grid | null = null;
    const pieces: ShellPiece[] = [];
    let unsubscribe_change: (() => void) | null = null;
    let stop_framing: (() => void) | null = null;
    let previous_model: AnalyticalReadout | null = null;

    void initSheetwrite()
      .then(async () => {
        if (disposed || current !== generation) return;
        // The registration probe must observe the page BEFORE this route ever
        // touches the optional XLSX package, so it runs exactly once, here.
        if (!probed) {
          probed = true;
          setProbe(await probeXlsxRegistration());
          if (disposed || current !== generation) return;
        }
        const base: Pick<GridOptions, "theme" | "config"> = {
          theme: CANVAS_THEME,
          config: {
            toolbar: false,
            contextMenu: [
              { action: "copy", label: "Copy imported value" },
              { action: "paste" },
              { action: "separator" },
              { label: "Export XLSX with fidelity report", onClick: () => void handle_download() },
              { label: "Compare XLSX round-trip", onClick: () => void handle_round_trip() },
            ],
          },
        };
        mounted =
          source.kind === "snapshot"
            ? createGridFromSnapshot(hosts.grid, source.snapshot, base)
            : createGrid(hosts.grid, { workbook: source.workbook, ...base });
        const live = mounted;
        // The first row of the file holds the names of its columns.
        if (source.kind === "csv") live.setFrozen(1);
        live.setSelection({
          kind: "cell",
          addr: { sheet: live.getActiveSheet(), row: 0, col: 0 },
        });
        pieces.push(
          createNameBox(hosts.formulaRow, live, { focusGrid: () => hosts.grid.focus() }),
          createFormulaBar(hosts.formulaRow, live, { focusGrid: () => hosts.grid.focus() }),
          createSelectionStatus(hosts.statusRow, live),
        );
        grid = live;
        window.__sheetwriteInteropGrid = live;
        stop_framing = frameOnStart(live, hosts.grid);
        previous_model = read_analytical_model(live);
        setModelReadout(previous_model);
        setModelChange(null);
        unsubscribe_change = live.on("change", (event) => {
          const next_model = read_analytical_model(live);
          setModelReadout(next_model);
          if (previous_model && next_model) {
            setModelChange({
              address: event.changes
                .map(({ addr }) => `${String(addr.sheet)}!R${addr.row + 1}C${addr.col + 1}`)
                .join(", "),
              committedCells: event.changes.length,
              changedResults: changed_analytical_results(previous_model, next_model),
            });
          }
          previous_model = next_model;
        });
        setGridReady(true);
        setStatus(
          `Loaded: ${source.label}. Edit any cell, then export, re-import, and compare it cell by cell.`,
        );
      })
      .catch((error: unknown) => {
        if (!disposed && current === generation) {
          setGridReady(false);
          setStatus(`Workbook could not load — ${describe_error(error)}`);
        }
      });

    unmount = () => {
      unsubscribe_change?.();
      stop_framing?.();
      setGridReady(false);
      for (const piece of pieces) piece.destroy();
      if (grid === mounted) {
        grid = null;
        delete window.__sheetwriteInteropGrid;
      }
      mounted?.destroy();
      if (source.kind === "csv") source.workbook.dispose();
    };
  };

  /** Opens CSV or TSV in the grid and says how it was read. */
  const mount_csv = async (
    source: File | string,
    label: (report: CsvReadReport, rows: number) => string,
  ): Promise<MountedCsv> => {
    await initSheetwrite();
    const started = performance.now();
    const { workbook, readReport: report, problems } = await openCsv(source);
    const ms = performance.now() - started;
    // The first row holds the names.
    const rows = (workbook.getWorkbook().sheets[0]?.rowCount ?? 1) - 1;
    if (disposed) workbook.dispose();
    else mount({ kind: "csv", label: label(report, rows), workbook });
    return { report, problems, rows, ms };
  };

  // Verify fixture provenance in-browser: hash committed bytes, compare to the manifest.
  void (async () => {
    for (const fixture of [...POSITIVE_FIXTURES, ...ADVERSARIAL_FIXTURES]) {
      try {
        const bytes = await fixture_bytes(fixture);
        const actual = await sha256Hex(bytes);
        if (disposed) return;
        setDigests(fixture.id, {
          state: actual === fixture.sha256 ? "verified" : "mismatch",
          actual,
          bytes: bytes.byteLength,
        });
      } catch (error) {
        if (disposed) return;
        setDigests(fixture.id, { state: "mismatch", actual: describe_error(error) });
      }
    }
  })();

  // The engine resolves --sheetwrite-* custom properties at grid mount. When
  // the site theme flips, re-run that resolution so the canvas repaints.
  const stop_theme = observeSiteTheme(() => grid?.replaceTheme(CANVAS_THEME));

  const handle_download = async () => {
    if (!grid) return;
    try {
      const outcome = await exportWorkbook(grid);
      setWarningLog({ operation: "XLSX export", warnings: outcome.warnings });
      downloadBytes(outcome.bytes, "sheetwrite-interoperability.xlsx", XLSX_MIME);
      setStatus(`Downloaded ${outcome.bytes.byteLength.toLocaleString("en")} bytes of .xlsx.`);
    } catch (error) {
      setStatus(`Export failed — ${describe_error(error)}`);
      throw new Error("Cannot export the workbook.", { cause: error });
    }
  };

  const handle_round_trip = async () => {
    if (!grid) return;
    setStatus("Exporting and re-importing the live document…");
    try {
      const report = await roundTripWorkbook(grid);
      setRoundTrip(report);
      setWarningLog({
        operation: "XLSX export, then re-import",
        warnings: [...report.exportWarnings, ...report.importWarnings],
      });
      setStatus(
        `Compared ${report.cellsCompared.toLocaleString("en")} stored cells. ${report.cellsMatched.toLocaleString("en")} matched; ${report.formulasPreserved}/${report.formulasBefore} formula sources preserved.`,
      );
    } catch (error) {
      setStatus(`Round-trip failed — ${describe_error(error)}`);
      throw new Error("Cannot compare the workbook round-trip.", { cause: error });
    }
  };

  const rich = () => POSITIVE_FIXTURES.find((fixture) => fixture.file === "libreoffice-rich.xlsx");

  const reset_workbench = () => {
    setFileReport(null);
    setBulkReport(null);
    setRoundTrip(null);
    setWarningLog(null);
    setFixtureLoad(null);
    mount({ kind: "snapshot", label: STARTING_SOURCE_LABEL, snapshot: createInteropSnapshot() });
  };

  mount({ kind: "snapshot", label: STARTING_SOURCE_LABEL, snapshot: createInteropSnapshot() });

  return {
    handleDownload: handle_download,
    handleRoundTrip: handle_round_trip,
    handleModelInput(row, col, value, label) {
      if (!grid) return;
      const outcome = grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: INTEROP_ASSUMPTIONS_SHEET, row, col },
            value: { kind: "literal", value },
          },
        ],
      });
      setStatus(
        outcome.status === "applied"
          ? `${label} changed through Grid.applyTransaction; live dependents recalculated.`
          : `${label} was not changed — transaction status: ${outcome.status}.`,
      );
    },
    async handleFile(file) {
      if (!file) return;
      if (!/\.(xlsx|csv|tsv)$/iu.test(file.name)) {
        setStatus("Choose an .xlsx, .csv or .tsv file. The live workbook has not changed.");
        return;
      }
      setStatus(`Importing ${file.name}…`);
      const started = performance.now();
      try {
        if (/\.[ct]sv$/iu.test(file.name)) {
          const opened = await mount_csv(file, () => file.name);
          setWarningLog(null);
          setFileReport({
            name: file.name,
            bytes: file.size,
            ms: opened.ms,
            sheets: 1,
            cells: (opened.rows + 1) * opened.report.columns.length,
            formulas: 0,
            warnings: opened.problems.length,
          });
        } else {
          const outcome = await importWorkbook(await file.arrayBuffer());
          setWarningLog({ operation: `Import of ${file.name}`, warnings: outcome.warnings });
          const cells = outcome.snapshot.sheets.flatMap((sheet) =>
            sheet.cells.flatMap((block) => block.cells),
          );
          setFileReport({
            name: file.name,
            bytes: file.size,
            ms: performance.now() - started,
            sheets: outcome.snapshot.sheets.length,
            cells: cells.length,
            formulas: cells.filter((cell) => cell.value.kind === "formula").length,
            warnings: outcome.warnings.length,
          });
          mount({ kind: "snapshot", label: file.name, snapshot: outcome.snapshot });
        }
        setRoundTrip(null);
        setFixtureLoad(null);
      } catch (error) {
        setStatus(`Import rejected — ${describe_error(error)}`);
        throw new Error("Cannot import this file. Check the file and try again.", {
          cause: error,
        });
      }
    },
    async handleBulkImport() {
      setStatus("Generating a sales CSV in this browser…");
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      try {
        const file = new File([createBulkSalesCsv()], "sales-ledger.csv", { type: "text/csv" });
        const { rows, report, ms } = await mount_csv(
          file,
          () => `Generated sales ledger · ${BULK_SALES_ROWS.toLocaleString("en")} orders`,
        );
        setBulkReport({ rows, columns: report.columns.length, ms, bytes: file.size });
        setRoundTrip(null);
        setFileReport(null);
        setWarningLog(null);
      } catch (error) {
        setStatus(`Generated CSV import failed — ${describe_error(error)}`);
        throw new Error("Cannot import the generated CSV.", { cause: error });
      }
    },
    async handleFixtureLoad(fixture) {
      setStatus(`Importing committed fixture ${fixture.file}…`);
      setFixtureLoad({ id: fixture.id, state: "loading", detail: "Importing committed bytes…" });
      try {
        const outcome = await importWorkbook(await fixture_bytes(fixture));
        setWarningLog({
          operation: `Import of ${fixture.file} (${fixture.producer})`,
          warnings: outcome.warnings,
        });
        setRoundTrip(null);
        mount({
          kind: "snapshot",
          label: `${fixture.file} — produced by ${fixture.producer}`,
          snapshot: outcome.snapshot,
        });
        const sheets = outcome.snapshot.sheets.length;
        let cells = 0;
        for (const sheet of outcome.snapshot.sheets) {
          for (const block of sheet.cells) cells += block.cells.length;
        }
        setFixtureLoad({
          id: fixture.id,
          state: "loaded",
          detail: `In the workbench now — ${sheets} sheet${sheets === 1 ? "" : "s"}, ${cells.toLocaleString("en")} cells, ${outcome.warnings.length} warning${outcome.warnings.length === 1 ? "" : "s"}.`,
        });
      } catch (error) {
        setFixtureLoad({
          id: fixture.id,
          state: "failed",
          detail: `Import failed — ${describe_error(error)}`,
        });
        setStatus(`Fixture import failed — ${describe_error(error)}`);
        throw new Error("Cannot import this fixture.", { cause: error });
      }
    },
    async runAllAttacks() {
      setStatus("Feeding hostile packages to the import path…");
      for (const fixture of ADVERSARIAL_FIXTURES) {
        try {
          setRejections(fixture.id, await expectRejection(await fixture_bytes(fixture)));
        } catch (error) {
          setRejections(fixture.id, {
            rejected: false,
            errorName: null,
            code: null,
            limit: null,
            message: describe_error(error),
          });
        }
      }
      const workbook = rich();
      if (workbook) {
        const bytes = await fixture_bytes(workbook);
        setAbortReport(await abortedImport(bytes));
        setCellCapReport(await expectRejection(bytes, { maxCells: 8 }));
      }
      setCsvCapReport(await delimitedCeilingDemo());
      setAttacksRunAt(Date.now());
      setStatus("Attack run finished — every input must show a typed rejection.");
    },
    async handleCsvExport() {
      if (!grid) return;
      try {
        setCsvPreview(await csvOfActiveSheet(grid));
        setStatus("Active sheet exported to CSV through the hardened text path.");
      } catch (error) {
        setStatus(`CSV export failed — ${describe_error(error)}`);
        throw new Error("Cannot export CSV.", { cause: error });
      }
    },
    async handleCsvDownload() {
      if (!grid) return;
      try {
        await grid.downloadCsv("sheetwrite-interoperability.csv", { prefixFormulaLikeText: true });
      } catch (error) {
        setStatus(`CSV download failed — ${describe_error(error)}`);
        throw new Error("Cannot download CSV.", { cause: error });
      }
    },
    async handleTsvExport() {
      if (!grid) return;
      try {
        const tsv = await tsvOfSelection(grid);
        setTsvPreview(tsv);
        setStatus(
          tsv === null
            ? "Select a cell or range in the grid first, then export the selection."
            : "Selection exported as TSV.",
        );
      } catch (error) {
        setStatus(`TSV export failed — ${describe_error(error)}`);
        throw new Error("Cannot export TSV.", { cause: error });
      }
    },
    async handlePasteImport(text) {
      setPasteError(null);
      try {
        if (text.trim() === "")
          throw new Error("Enter a row of names and at least one row below it.");
        await mount_csv(
          text,
          ({ delimiter }, rows) => `Pasted ${delimiter === "\t" ? "TSV" : "CSV"} (${rows} rows)`,
        );
        setRoundTrip(null);
        setWarningLog(null);
        setFixtureLoad(null);
      } catch (error) {
        setPasteError(errorText(error));
        throw new Error("Cannot import the pasted text.", { cause: error });
      }
    },
    loadInjectionProbe() {
      setRoundTrip(null);
      setFileReport(null);
      setBulkReport(null);
      setCsvPreview(null);
      mount({
        kind: "snapshot",
        label: "CSV and TSV · literal injection probe",
        snapshot: createInjectionSnapshot(),
      });
    },
    resetWorkbench: reset_workbench,
    dispose() {
      disposed = true;
      stop_theme();
      unmount?.();
      unmount = null;
    },
  };
}
