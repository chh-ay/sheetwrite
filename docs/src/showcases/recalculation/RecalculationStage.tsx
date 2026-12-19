import type {
  MeasuredRun,
  RecalculationScenario,
  RecalculationSnapshot,
  RunKind,
} from "@docs/showcases/scenarios/recalculation.js";
import { createEffect, For, Show } from "solid-js";

import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
  ShowcaseStatus,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { DemoGrid } from "../ui/feature-controls.js";
import { milliseconds, setFirstCalculationMs } from "./timing.js";

const RUN_LABEL: Readonly<Record<RunKind, string>> = {
  "fan-out": "Price change",
  lookups: "Lookups moved",
};

/** The latest run of one kind. */
const latest = (runs: readonly MeasuredRun[], kind: RunKind) =>
  runs.find((run) => run.kind === kind);

export interface RecalculationStageProps {
  readonly rows: number;
  readonly lookups: number;
  readonly formulaCount: number;
  readonly seriesLength: number;
  /** The cell every revenue formula reads, such as `$B$2`. */
  readonly priceChangeCell: string;
}

const DOLLARS = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});
const money = (value: unknown) => (typeof value === "number" ? DOLLARS.format(value) : "…");

/** The middle value; the mean of the two middle values for an even count. */
function median(values: readonly number[]): number {
  const sorted = [...values].sort((left, right) => left - right);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? (sorted[middle] ?? 0)
    : ((sorted[middle - 1] ?? 0) + (sorted[middle] ?? 0)) / 2;
}

/** The recent runs as bars, scaled to the slowest one; before the first, the load progress. */
function RunBars(props: {
  readonly runs: readonly MeasuredRun[];
  readonly snapshot: RecalculationSnapshot | null;
  readonly formulaCount: number;
}) {
  const slowest = () => Math.max(...props.runs.map((run) => run.recalcMs + run.paintMs));
  return (
    <Show
      fallback={
        <ShowcaseStatus tone="neutral">
          {props.snapshot?.firstCalculationMs == null
            ? `Calculating ${(props.snapshot?.loadedFormulas ?? 0).toLocaleString("en")} of ${props.formulaCount.toLocaleString("en")} formulas…`
            : "No edits measured yet"}
        </ShowcaseStatus>
      }
      when={props.runs.length > 0}
    >
      <ol class="sw-feature-runs" data-testid="recalc-runs">
        <For each={props.runs}>
          {(run) => (
            <li>
              <span>{RUN_LABEL[run.kind]}</span>
              <span
                aria-hidden="true"
                class="sw-feature-runs__bar"
                style={{ width: `${((run.recalcMs + run.paintMs) / slowest()) * 100}%` }}
              >
                <span
                  style={{ width: `${(run.recalcMs / (run.recalcMs + run.paintMs)) * 100}%` }}
                />
              </span>
              <span>{milliseconds(run.recalcMs)}</span>
            </li>
          )}
        </For>
      </ol>
    </Show>
  );
}

/** The recalculation showcase's island: the 100,000-row model and its timed edits. */
export function RecalculationStage(props: RecalculationStageProps) {
  const live = createLiveScenario<RecalculationScenario, RecalculationSnapshot>(() =>
    import("./boot.js").then(
      ({ createRecalculationScenario: create_recalculation_scenario }) =>
        create_recalculation_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  createEffect(() => setFirstCalculationMs(live.snapshot()?.firstCalculationMs ?? null));
  const busy = () => action.disabled() || (live.snapshot()?.running ?? true);
  const runs = () => live.snapshot()?.runs ?? [];
  const fan_out = () =>
    runs()
      .filter((entry) => entry.kind === "fan-out")
      .map((entry) => entry.recalcMs);

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={busy()}
            icon="bolt"
            label="Change the price"
            onClick={() => void action.run("The price change", (current) => current.changePrices())}
            primary
            result={
              <Show
                fallback={`Times ${props.rows.toLocaleString("en")} revenue formulas`}
                when={latest(runs(), "fan-out")}
              >
                {(run) => (
                  <>
                    Recalculated in{" "}
                    <span data-testid="recalc-fan-out">{milliseconds(run().recalcMs)}</span>
                  </>
                )}
              </Show>
            }
            title="Recalculate every revenue formula"
          />
          <ShowcaseAction
            disabled={busy()}
            icon="search"
            label="Move the lookups"
            onClick={() => void action.run("The lookup move", (current) => current.moveLookups())}
            result={
              <Show
                fallback={`Times ${props.lookups.toLocaleString("en")} XLOOKUPs`}
                when={latest(runs(), "lookups")}
              >
                {(run) => (
                  <>
                    Recalculated in{" "}
                    <span data-testid="recalc-lookups">{milliseconds(run().recalcMs)}</span>
                  </>
                )}
              </Show>
            }
            title="Recalculate every lookup"
          />
          <ShowcaseAction
            disabled={busy()}
            icon="play"
            label={`Run ${props.seriesLength} price changes`}
            onClick={() => void action.run("The series", (current) => current.runSeries())}
            result={
              fan_out().length > 1
                ? `Median of ${fan_out().length}: ${milliseconds(median(fan_out()))}`
                : "Shows the median time"
            }
            title="Time a series"
          />
        </ShowcaseActions>
      }
      controls={
        <>
          <ShowcaseControlGroup
            description={`Every revenue formula reads the price-change cell ${props.priceChangeCell.replaceAll("$", "")}; each XLOOKUP searches ${props.rows.toLocaleString("en")} SKUs.`}
            title="Totals"
          >
            <ShowcaseReadout
              items={[
                { label: "Total revenue", value: money(live.snapshot()?.revenue) },
                { label: "Looked-up prices", value: money(live.snapshot()?.lookupTotal) },
              ]}
            />
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description="Engine time, then the frame after it."
            title="The last edit, in order"
          >
            <Show when={runs()[0]}>
              {(run) => (
                <ShowcaseReadout
                  items={[
                    { label: "1 · Edit applied", value: "0 ms" },
                    { label: "2 · Results readable", value: `+${milliseconds(run().recalcMs)}` },
                    {
                      label: "3 · Frame painted",
                      value: `+${milliseconds(run().recalcMs + run().paintMs)}`,
                    },
                  ]}
                />
              )}
            </Show>
            <ActionError error={action.error()} />
          </ShowcaseControlGroup>
          <ShowcaseControlGroup title="Recent edits">
            <RunBars formulaCount={props.formulaCount} runs={runs()} snapshot={live.snapshot()} />
          </ShowcaseControlGroup>
        </>
      }
      demo={
        <>
          <DemoGrid
            host={live.host}
            label={`${props.rows.toLocaleString("en")}-row model`}
            testId="recalc-grid"
          />
          <ActionError error={live.error()} />
        </>
      }
      demoLabel="Live recalculation model"
    />
  );
}
