import type { Grid } from "@sheetwrite/core";
import { createSignal, onCleanup } from "solid-js";

import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseKeys,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario } from "../lib/live-scenario.js";
import type { AnalysisScenario } from "../scenarios/analysis.js";

/** What the reader has done in the workbook, read from its grid. */
interface AnalysisProgress {
  readonly foundDip: boolean;
  readonly rearranged: boolean;
  readonly filteredMix: boolean;
  readonly insertedChart: boolean;
}

/** Reads the progress against how the workbook opened: its pivots' fields and its number of charts. */
function watch_progress(scenario: AnalysisScenario, grid: Grid): () => AnalysisProgress {
  const sheets = ["orders", "summary", "mix"] as const;
  const rows = () => (grid.getPivots("summary")[0]?.rows ?? []).join();
  const region = () =>
    (grid.getPivots("mix")[0]?.filters ?? []).map(({ values }) => values?.length).join();
  const charts = () => sheets.reduce((sum, sheet) => sum + grid.getCharts(sheet).length, 0);
  const opened = { rows: rows(), region: region(), charts: charts() };
  return () => {
    const dip = scenario.dipCell();
    const selection = grid.getSelection();
    return {
      foundDip:
        dip !== null &&
        selection?.kind === "cell" &&
        selection.addr.sheet === dip.sheet &&
        selection.addr.row === dip.row &&
        selection.addr.col === dip.col,
      rearranged: rows() !== opened.rows,
      filteredMix: region() !== opened.region,
      insertedChart: charts() > opened.charts,
    };
  };
}

declare global {
  interface Window {
    __sheetwriteAnalysisGrid?: Grid;
  }
}

/** Chart keys, as the object layer implements them. */
const KEYS = [
  { keys: ["Enter"], does: "Open the selected chart's panel" },
  { keys: ["←", "→", "↑", "↓"], does: "Move the chart by one pixel" },
  { keys: ["Shift", "↓"], does: "Move the chart by one cell" },
  { keys: ["Delete"], does: "Remove the chart" },
  { keys: ["Esc"], does: "Return to the grid" },
] as const;

/** The story's facts, read from the orders on the server. */
export interface AnalysisStageProps {
  readonly workbookTitle: string;
  readonly dipRegion: string;
  /** The price change's month, such as "March 2026". */
  readonly priceChangeMonth: string;
  readonly priceChangePercent: number;
  readonly launchProduct: string;
  readonly launchMonth: string;
}

const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});

/** The analysis showcase's island: the orders workbook with its pivot and chart. */
export function AnalysisStage(props: AnalysisStageProps) {
  let host_element: HTMLElement | undefined;
  const [dip_total, set_dip_total] = createSignal<{ start: number; now: number } | null>(null);
  const [progress, set_progress] = createSignal<AnalysisProgress | null>(null);
  let stop_change: (() => void) | undefined;
  onCleanup(() => stop_change?.());
  const live = createLiveScenario<AnalysisScenario>(
    () =>
      import("./boot.js").then(
        ({ createAnalysisScenario: create_analysis_scenario }) => create_analysis_scenario,
      ),
    {
      onReady: (scenario) => {
        const grid = scenario.grid();
        if (!grid) return;
        window.__sheetwriteAnalysisGrid = grid;
        const start = scenario.dipTotal();
        if (start === null) return;
        set_dip_total({ start, now: start });
        const read_progress = watch_progress(scenario, grid);
        const stops = [
          grid.on("change", () => {
            const now = scenario.dipTotal();
            if (now !== null) set_dip_total({ start, now });
            set_progress(read_progress());
          }),
          grid.on("selection", () => set_progress(read_progress())),
        ];
        stop_change = () => stops.forEach((stop) => stop());
      },
      onDispose: () => {
        stop_change?.();
        delete window.__sheetwriteAnalysisGrid;
      },
    },
  );

  const go_to_dip_order = () => {
    const scenario = live.scenario();
    const grid = scenario?.grid();
    const addr = scenario?.dipOrder();
    if (!grid || !addr) return;
    grid.setActiveSheet(addr.sheet);
    grid.setSelection({ kind: "cell", addr });
    grid.scrollToCell(addr);
    // Typing then edits the order, so the step works without a click.
    host_element?.querySelector<HTMLElement>(".sheetwrite")?.focus();
  };

  const dip_readout = () => {
    const total = dip_total();
    if (total === null) return "";
    const label = `${props.dipRegion}, ${props.priceChangeMonth}:`;
    return total.now === total.start
      ? `${label} ${money.format(total.now)}`
      : `${label} ${money.format(total.start)} → ${money.format(total.now)}`;
  };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            done={progress()?.foundDip === true}
            hint={`The ${props.dipRegion} line falls after a ${props.priceChangePercent}% price rise. Select ${props.dipRegion} in ${props.priceChangeMonth}.`}
            title="Find the dip"
          />
          <ShowcaseAction
            disabled={live.scenario()?.grid() == null}
            done={dip_total() !== null && dip_total()?.now !== dip_total()?.start}
            hint="Then type a new revenue and press Enter."
            icon="search"
            label="Go to the order"
            onClick={go_to_dip_order}
            primary
            result={dip_readout()}
            title="Change the order behind it"
          />
          <ShowcaseAction
            done={progress()?.rearranged === true}
            hint={`Select a pivot cell, then drag Product to Rows: ${props.launchProduct} launches in ${props.launchMonth}.`}
            title="Rearrange the pivot"
          />
          <ShowcaseAction
            done={progress()?.filteredMix === true}
            hint={`On the Quarterly mix sheet, pick ${props.dipRegion} in the Region filter.`}
            title="Filter the quarterly mix"
          />
          <ShowcaseAction
            done={progress()?.insertedChart === true}
            hint="Select a pivot cell, then Insert › Chart › Column."
            title="Insert a chart"
          />
        </ShowcaseActions>
      }
      controls={
        <ShowcaseControlGroup title="Chart keys">
          <ShowcaseKeys keys={KEYS} />
        </ShowcaseControlGroup>
      }
      demo={
        <>
          <div
            class="sw-showcase__grid"
            data-testid="analysis-window"
            ref={(element) => {
              host_element = element;
              live.host(element);
            }}
          />
          <ActionError error={live.error()} />
        </>
      }
      demoLabel="Live analysis workbook"
      demoTitle={props.workbookTitle}
    />
  );
}
