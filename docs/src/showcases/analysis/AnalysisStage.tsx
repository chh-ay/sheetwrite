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
        stop_change = grid.on("change", () => {
          const now = scenario.dipTotal();
          if (now !== null) set_dip_total({ start, now });
        });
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
            hint={`Read the ${props.dipRegion} line in the chart: it falls after the ${props.priceChangePercent}% price rise.`}
            label="Find the dip"
          />
          <ShowcaseAction
            disabled={live.scenario()?.grid() == null}
            hint="then type a new revenue and press Enter."
            icon="search"
            label="Go to the order"
            onClick={go_to_dip_order}
            result={dip_readout()}
          />
          <ShowcaseAction
            hint={`Select a pivot cell (or right-click › Show Field List), then drag Product to Rows. The ${props.launchProduct} product launches in ${props.launchMonth}.`}
            label="Rearrange the pivot"
          />
          <ShowcaseAction
            hint={`Under the chart, pick ${props.dipRegion} in the quarterly mix's Region filter: each quarter shows as a share of the channel's revenue.`}
            label="Filter the quarterly mix"
          />
          <ShowcaseAction
            hint="Select a pivot cell, then Insert › Chart › Column: as in Excel, it adds a PivotChart of the pivot."
            label="Insert a chart"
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
