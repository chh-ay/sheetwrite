/** @jsxImportSource react */
import type { GridConfig } from "@sheetwrite/core";
/**
 * React controlled-analytics workbench. Consumes the shared analytics scenario
 * through `useAnalyticsWorkbench`: query/filter controls, formula entry with
 * live recalculation, KPI summaries derived from real engine formulas,
 * search/replace, undo/redo, CSV/XLSX workflow entry points, renderer state,
 * and the adapter's reset/reconciliation lifecycle — all as React state.
 */
import workerUrl from "@sheetwrite/core/worker?worker&url";
import { SheetwriteGrid } from "@sheetwrite/react";
import type { KeyboardEvent, ChangeEvent as ReactChangeEvent } from "react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { money, useAnalyticsWorkbench } from "./react-analytics.js";
import { ANALYTICS_MARKETS, ANALYTICS_SEGMENTS, ANALYTICS_THEME } from "./scenarios/analytics.js";
import { DemoButton } from "./ui/DemoButton.js";
import { DemoRenderingMode } from "./ui/DemoRenderingMode.js";
import { DemoSelect } from "./ui/DemoSelect.js";
import { Icon } from "./ui/Icon.js";
import { ActionError, pendingProps } from "./ui/use-action.js";

import "@sheetwrite/react/styles.css";

const GRID_CONFIG: GridConfig = {
  toolbar: true,
  contextMenu: [
    { action: "copy", label: "Copy analysis value" },
    { action: "paste" },
    { action: "clearFilter", label: "Clear analysis filter" },
    { action: "separator" },
    { action: "downloadCsv", label: "Export analysis CSV" },
    { action: "exportXlsx", label: "Export analysis workbook" },
  ],
};
const MARKET_OPTIONS = [
  { label: "All markets", value: "all" },
  ...ANALYTICS_MARKETS.map((value) => ({ label: value, value })),
];
const SEGMENT_OPTIONS = [
  { label: "All segments", value: "all" },
  ...ANALYTICS_SEGMENTS.map((value) => ({ label: value, value })),
];

function kpi_text(value: number | null): string {
  return value === null ? "—" : money.format(value);
}

/** Layout effect that also runs through SSR without warnings. */
const use_stage_layout_effect = typeof window === "undefined" ? useEffect : useLayoutEffect;

export default function ReactWorkbench() {
  const grid_host_ref = useRef<HTMLDivElement | null>(null);
  const [grid_host_width, set_grid_host_width] = useState(0);
  // Column widths follow the real stage: the Grid pads its host with empty
  // letter columns past the sheet schema, so the workbook is fitted to the
  // measured host before the Grid is constructed (see fitColumnsToHost).
  use_stage_layout_effect(() => {
    const host = grid_host_ref.current;
    if (host) set_grid_host_width(host.clientWidth);
  }, []);
  const bench = useAnalyticsWorkbench({ gridHostWidth: grid_host_width });
  const { fitGridColumns: fit_grid_columns } = bench;
  const has_matches = (bench.matches?.matches.length ?? 0) > 0;

  // A resized stage re-fits the declared columns: at most one fit per frame,
  // and the fit itself skips the re-layout when no width moved.
  useEffect(() => {
    const host = grid_host_ref.current;
    if (!host || grid_host_width === 0) return;
    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => fit_grid_columns(host.clientWidth));
    });
    observer.observe(host);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [fit_grid_columns, grid_host_width]);

  function on_search_key_down(event: KeyboardEvent<HTMLInputElement>): void {
    if (event.key === "Enter") bench.runSearch(bench.query);
  }

  function on_formula_key_down(event: KeyboardEvent<HTMLInputElement>): void {
    if (event.key === "Enter") bench.commitFormulaDraft();
  }

  function on_import_change(event: ReactChangeEvent<HTMLInputElement>): void {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file) void bench.importCsv(file);
  }

  return (
    <section className="sw-demo-app sw-rwb" data-framework="react">
      <div className="sw-demo-main sw-rwb__main" id="workbench">
        <header className="sw-demo-controlbar sw-rwb-commandbar">
          <div className="sw-demo-controlbar__identity">
            <span className="sw-demo-product__mark" aria-hidden="true">
              <Icon name="sheet" />
            </span>
            <div>
              <h2>Pipeline analytics</h2>
              <span>React-controlled analytics</span>
            </div>
          </div>
          <div className="sw-demo-controlbar__controls" role="toolbar" aria-label="Query controls">
            <fieldset className="sw-rwb-cluster" aria-label="Filters">
              <DemoSelect
                label="Market"
                value={bench.market}
                options={MARKET_OPTIONS}
                onValueChange={bench.chooseMarket}
              />
              <DemoSelect
                label="Segment"
                value={bench.segment}
                options={SEGMENT_OPTIONS}
                onValueChange={bench.chooseSegment}
              />
            </fieldset>
            <fieldset className="sw-rwb-cluster sw-rwb-cluster--view" aria-label="View">
              <DemoButton type="button" variant="quiet" onClick={bench.rankByArr}>
                Rank by ARR
              </DemoButton>
              <DemoButton type="button" variant="quiet" onClick={bench.resetView}>
                Reset view
              </DemoButton>
            </fieldset>
          </div>
          <button
            className="sheetwrite-button"
            data-variant="primary"
            type="button"
            disabled={bench.generation === 0}
            onClick={() => bench.chooseMarket(bench.market === "Tokyo" ? "all" : "Tokyo")}
          >
            {bench.market === "Tokyo" ? "Show all markets" : "Focus Tokyo accounts"}
          </button>
          <output className="sw-workbench-readout" aria-live="polite">
            <strong>{bench.visibleRows.toLocaleString()}</strong>
            <span>accounts in the controlled view</span>
          </output>
          <span
            className="sw-demo-controlbar__state sw-rwb-sync"
            data-state={bench.generation === 0 ? "pending" : "resolved"}
            role="status"
          >
            <Icon name="monitor" />
            {/* Both labels share one grid cell, so the strip keeps its width when the label changes. */}
            <span className="sw-rwb-sync__label">
              <span aria-hidden={bench.generation !== 0}>Connecting</span>
              <span aria-hidden={bench.generation === 0}>React synced</span>
            </span>
          </span>
        </header>

        <div className="sw-rwb-editrow" role="toolbar" aria-label="Editing controls">
          <span className="sw-rwb-editrow__label">Change selected cell</span>
          <fieldset className="sw-rwb-cluster sw-rwb-cluster--formula" aria-label="Formula">
            <span className="sw-rwb-editrow__address" data-testid="selection-address">
              {bench.formulaAddress
                ? `R${bench.formulaAddress.row + 1} C${bench.formulaAddress.col + 1}`
                : "No cell"}
            </span>
            <label className="sw-rwb-editrow__field sw-rwb-editrow__field--formula">
              <span className="sw-visually-hidden">Formula or value</span>
              <input
                aria-label="Formula or value"
                data-testid="formula-input"
                type="text"
                value={bench.formulaDraft}
                placeholder="Enter a value or formula"
                disabled={bench.readOnly || bench.formulaAddress === null}
                onChange={(event) => bench.editFormulaDraft(event.target.value)}
                onKeyDown={on_formula_key_down}
              />
            </label>
            <DemoButton
              type="button"
              onClick={bench.commitFormulaDraft}
              disabled={bench.readOnly || bench.formulaAddress === null}
            >
              Apply change
            </DemoButton>
          </fieldset>
        </div>

        <div className="sw-rwb-workspace">
          <div className="sw-demo-grid" ref={grid_host_ref}>
            <ActionError error={bench.initializationError} />
            {grid_host_width > 0 ? (
              <SheetwriteGrid
                ref={bench.gridRef}
                workbook={bench.workbook}
                data={bench.dataset}
                presentation="data-grid"
                theme={ANALYTICS_THEME}
                readOnly={bench.readOnly}
                renderer={bench.renderer}
                workerUrl={bench.renderer === "worker" ? workerUrl : undefined}
                config={GRID_CONFIG}
                style={{ height: "100%" }}
                onReady={bench.onReady}
                onInitializationError={bench.onInitializationError}
                onGridChange={bench.onGridChange}
                onSelectionChange={bench.onSelectionChange}
              />
            ) : null}
          </div>

          <aside className="sw-rwb-state" aria-label="Controlled analytics state">
            <header className="sw-rwb-state__header">
              <div>
                <span>Controlled output</span>
                <strong>Query and summary values</strong>
              </div>
              <span
                className="sw-rwb-state__phase"
                data-state={bench.generation === 0 ? "pending" : "resolved"}
              >
                {bench.generation === 0 ? "Pending" : "Live"}
              </span>
            </header>

            <dl className="sw-rwb-query" aria-label="Controlled query">
              <div>
                <dt>Rows</dt>
                <dd>
                  <span data-testid="rows-visible">{bench.visibleRows.toLocaleString()}</span>{" "}
                  visible
                </dd>
              </div>
              <div>
                <dt>Query</dt>
                <dd>
                  {bench.market === "all" ? "All markets" : bench.market} ·{" "}
                  {bench.segment === "all" ? "All segments" : bench.segment}
                </dd>
              </div>
            </dl>

            <dl className="sw-rwb-kpis" aria-label="Derived summaries">
              <div className="sw-rwb-kpi">
                <dt>Total ARR</dt>
                <dd data-testid="kpi-total" data-raw={bench.kpis.total ?? ""}>
                  {kpi_text(bench.kpis.total)}
                </dd>
              </div>
              <div className="sw-rwb-kpi">
                <dt>Average deal</dt>
                <dd data-testid="kpi-average" data-raw={bench.kpis.average ?? ""}>
                  {kpi_text(bench.kpis.average)}
                </dd>
              </div>
              <div className="sw-rwb-kpi">
                <dt>Largest deal</dt>
                <dd data-testid="kpi-largest" data-raw={bench.kpis.largest ?? ""}>
                  {kpi_text(bench.kpis.largest)}
                </dd>
              </div>
              <div className="sw-rwb-kpi" data-focused={bench.market !== "all"}>
                <dt>{bench.market === "all" ? "All-market ARR" : `${bench.market} ARR`}</dt>
                <dd data-testid="kpi-market" data-raw={bench.kpis.market ?? ""}>
                  {kpi_text(bench.kpis.market)}
                </dd>
              </div>
            </dl>

            <div className="sw-rwb-history">
              <div className="sw-rwb-history__heading">
                <span>Grid history</span>
                <strong data-testid="selection">{bench.selection}</strong>
              </div>
              <div className="sw-rwb-history__actions" role="toolbar" aria-label="History controls">
                <DemoButton type="button" variant="quiet" onClick={bench.undo}>
                  Undo
                </DemoButton>
                <DemoButton type="button" variant="quiet" onClick={bench.redo}>
                  Redo
                </DemoButton>
              </div>
              <span aria-live="polite" data-react-activity data-testid="activity">
                {bench.activity[0]?.message}
              </span>
            </div>

            <output className="sw-rwb-generation" aria-label="Grid lifecycle state">
              Gen <span data-testid="generation">{bench.generation}</span>
              <span aria-hidden="true"> / </span>
              <span data-testid="ready-reason">{bench.readyReason}</span>
            </output>
          </aside>
        </div>

        <details className="sw-rwb-tools">
          <summary>
            <span>Secondary tools</span>
            <small>Find & replace · native editing · data exchange · runtime</small>
          </summary>
          <div className="sw-rwb-tools__shelf">
            <section className="sw-rwb-toolgroup sw-rwb-toolgroup--find" aria-labelledby="rwb-find">
              <h3 id="rwb-find">Find & replace</h3>
              <div
                className="sw-rwb-toolgroup__controls"
                role="toolbar"
                aria-label="Search and replace"
              >
                <fieldset className="sw-rwb-cluster" aria-label="Account search">
                  <label className="sw-rwb-tools__field">
                    <span className="sw-visually-hidden">Search accounts</span>
                    <input
                      aria-label="Search accounts"
                      type="search"
                      value={bench.query}
                      placeholder="Beacon Ridge"
                      onChange={(event) => bench.setQuery(event.target.value)}
                      onKeyDown={on_search_key_down}
                    />
                  </label>
                  <DemoButton type="button" onClick={() => bench.runSearch(bench.query)}>
                    Find
                  </DemoButton>
                  <DemoButton type="button" onClick={bench.findPrev} disabled={!has_matches}>
                    Previous
                  </DemoButton>
                  <DemoButton type="button" onClick={bench.findNext} disabled={!has_matches}>
                    Next
                  </DemoButton>
                </fieldset>
                <fieldset className="sw-rwb-cluster" aria-label="Replace">
                  <label className="sw-rwb-tools__field">
                    <span className="sw-visually-hidden">Replacement text</span>
                    <input
                      aria-label="Replacement text"
                      data-testid="replace-input"
                      type="text"
                      value={bench.replacement}
                      placeholder="Replace with…"
                      disabled={bench.readOnly}
                      onChange={(event) => bench.setReplacement(event.target.value)}
                    />
                  </label>
                  <DemoButton
                    type="button"
                    onClick={bench.replaceCurrent}
                    disabled={bench.readOnly || !has_matches}
                  >
                    Replace
                  </DemoButton>
                  <DemoButton
                    type="button"
                    onClick={bench.replaceAll}
                    disabled={bench.readOnly || !has_matches}
                  >
                    Replace all
                  </DemoButton>
                </fieldset>
              </div>
              <span className="sw-rwb-matchcount" role="status">
                Matches ·{" "}
                <strong data-testid="matches">
                  {bench.matches ? bench.matches.matches.length.toLocaleString() : "—"}
                </strong>
              </span>
            </section>

            <section
              className="sw-rwb-toolgroup sw-rwb-toolgroup--native"
              aria-labelledby="rwb-native"
            >
              <h3 id="rwb-native">Native editing</h3>
              <p>
                Use <kbd>Ctrl/⌘ C</kbd> and <kbd>Ctrl/⌘ V</kbd> in the Grid. Drag the selection
                handle to fill; both flows land in the same undo history.
              </p>
            </section>

            <section className="sw-rwb-toolgroup sw-rwb-toolgroup--data" aria-labelledby="rwb-data">
              <h3 id="rwb-data">Data exchange</h3>
              <div className="sw-rwb-toolgroup__controls" role="toolbar" aria-label="Data workflow">
                <fieldset className="sw-rwb-cluster" aria-label="Data exchange">
                  <DemoButton
                    type="button"
                    {...pendingProps(bench.csvAction.pending)}
                    onClick={bench.exportCsv}
                  >
                    {bench.csvAction.pending ? "Exporting CSV…" : "Export CSV"}
                  </DemoButton>
                  <DemoButton
                    type="button"
                    {...pendingProps(bench.xlsxAction.pending)}
                    onClick={() => void bench.exportXlsx()}
                  >
                    {bench.xlsxAction.pending ? "Exporting XLSX…" : "Export XLSX"}
                  </DemoButton>
                  <label className="sw-rwb-workflow__import">
                    {bench.importAction.pending ? "Importing CSV…" : "Import CSV"}
                    <input
                      aria-label="Import CSV file"
                      data-testid="import-csv"
                      type="file"
                      accept=".csv,text/csv"
                      disabled={bench.readOnly || bench.importAction.pending}
                      aria-busy={bench.importAction.pending || undefined}
                      onChange={on_import_change}
                    />
                  </label>
                  <a
                    className="sw-rwb-workflow__link"
                    data-testid="interop-link"
                    href="/showcases/interoperability/"
                  >
                    Fidelity proofs
                  </a>
                </fieldset>
              </div>
              <ActionError
                error={bench.csvAction.error ?? bench.xlsxAction.error ?? bench.importAction.error}
              />
            </section>

            <section
              className="sw-rwb-toolgroup sw-rwb-toolgroup--runtime"
              aria-labelledby="rwb-runtime"
            >
              <h3 id="rwb-runtime">Runtime</h3>
              <div
                className="sw-rwb-toolgroup__controls"
                role="toolbar"
                aria-label="Grid lifecycle"
              >
                <DemoButton type="button" onClick={bench.reloadDataset}>
                  Reload dataset
                </DemoButton>
                <DemoButton
                  type="button"
                  aria-pressed={bench.readOnly}
                  onClick={bench.toggleReadOnly}
                >
                  Read-only
                </DemoButton>
                <DemoRenderingMode
                  label="Rendering thread"
                  mode={bench.renderer}
                  onModeChange={bench.chooseRenderer}
                />
              </div>
              <output
                data-testid="renderer"
                data-fallback-count={bench.rendererFallback?.count ?? 0}
              >
                Requested: {bench.renderer === "worker" ? "Web Worker" : "Main thread"} · Active:{" "}
                {bench.activeRenderer === "worker" ? "Web Worker" : "Main thread"}
                {bench.rendererFallback ? ` · Fallback: ${bench.rendererFallback.reason}` : ""}
              </output>
            </section>
          </div>
        </details>
      </div>
    </section>
  );
}
