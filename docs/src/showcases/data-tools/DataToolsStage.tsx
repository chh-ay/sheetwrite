import { createEffect, createSignal, For } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { Select } from "../../components/Select.js";
import { ActionError, useAction } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario } from "../lib/live-scenario.js";
import type {
  DataAction,
  DataSnapshot,
  DataToolsScenario,
  ProbeKey,
  ProbeResult,
} from "../scenarios/data-tools.js";
import { Button } from "../ui/Button.js";
import { setDataSnapshot } from "./store.js";

/** Empty region selects no Region filter in the scenario. */
const ALL_REGIONS = "";

/** One guarded column and the probe that tries to break its rule. */
export interface DataRuleProbe {
  readonly key: ProbeKey;
  readonly header: string;
  readonly rule: string;
  readonly tryLabel: string;
}

/** Props of {@link DataToolsStage}, from the scenario's checked data. */
export interface DataToolsStageProps {
  readonly rules: readonly DataRuleProbe[];
}

function probe_text(result: ProbeResult | null): string {
  if (result === null) return "Not tried yet.";
  if (result.outcome === "rejected") return `Rejected. Still ${result.stored}.`;
  if (result.outcome === "warned") return `Saved with a warning: ${result.stored}.`;
  if (result.outcome === "informed") return `Saved with a note: ${result.stored}.`;
  return `Saved: ${result.stored}.`;
}

type Snapshot = () => DataSnapshot | null;

/** Try each guarded column, as a user editing the stored order would. */
function RuleControls(props: {
  readonly rules: readonly DataRuleProbe[];
  readonly snapshot: Snapshot;
  readonly disabled: boolean;
  readonly probe: (key: ProbeKey) => void;
}) {
  return (
    <ShowcaseControlGroup
      description="Each rule guards the stored order, so it holds while the view is filtered. The lock is a UI policy for your users: enforce the same rule on your server."
      title="Rules on the data"
    >
      <ul class="sw-data-rules">
        <For each={props.rules}>
          {(rule) => {
            const result = () => props.snapshot()?.probes[rule.key] ?? null;
            return (
              <li>
                <strong>{rule.header}</strong>
                <span>{rule.rule}</span>
                <Button disabled={props.disabled} onClick={() => props.probe(rule.key)}>
                  <Icon name="shield" />
                  {rule.tryLabel}
                </Button>
                <output
                  class="sw-data-result"
                  data-outcome={result()?.outcome ?? "idle"}
                  data-stored={result()?.stored}
                  data-testid={`data-probe-${rule.key}`}
                >
                  {probe_text(result())}
                </output>
              </li>
            );
          }}
        </For>
      </ul>
    </ShowcaseControlGroup>
  );
}

/** Hidden rows and columns, which compose with the filters and the batch group. */
function HideControls(props: {
  readonly snapshot: Snapshot;
  readonly disabled: boolean;
  readonly run: (action: DataAction) => void;
}) {
  return (
    <ShowcaseControlGroup
      description="Hidden rows and columns stay hidden when the filters clear."
      title="Hide"
    >
      <div class="sw-data-actions">
        <Button disabled={props.disabled} onClick={() => props.run("rows")}>
          <Icon name={props.snapshot()?.hiddenRows ? "eye" : "eye-off"} />
          {props.snapshot()?.hiddenRows ? "Unhide rows" : "Hide rows 26–28"}
        </Button>
        <Button disabled={props.disabled} onClick={() => props.run("columns")}>
          <Icon name={props.snapshot()?.hiddenColumns ? "eye" : "eye-off"} />
          {props.snapshot()?.hiddenColumns ? "Unhide columns" : "Hide freight & owner"}
        </Button>
      </div>
    </ShowcaseControlGroup>
  );
}

/** The data tools showcase's island: the dispatch queue and its filters, groups and rules. */
export function DataToolsStage(props: DataToolsStageProps) {
  const live = createLiveScenario<DataToolsScenario, DataSnapshot>(() =>
    import("./boot.js").then(
      ({ createDataToolsScenario: create_data_tools_scenario }) => create_data_tools_scenario,
    ),
  );
  const [region, set_region] = createSignal(ALL_REGIONS);
  const [customer, set_customer] = createSignal("");
  const action = useAction();
  createEffect(() => setDataSnapshot(live.snapshot()));

  const run = (command: DataAction) =>
    void action.run(
      () => live.scenario()?.run(command),
      (cause) => `Data action failed: ${String(cause)}`,
    );
  const probe = (key: ProbeKey) =>
    void action.run(
      () => live.scenario()?.probe(key),
      (cause) => `Probe failed: ${String(cause)}`,
    );
  const filter = (next_region: string, next_customer: string) => {
    set_region(next_region);
    set_customer(next_customer);
    // The region and customer show the new filter at once, so it must apply
    // even when chosen while another action runs.
    void action.runLatest(
      () => live.scenario()?.filter(next_region, next_customer),
      (cause) => `Filter failed: ${String(cause)}`,
    );
  };
  const clear = () => {
    set_region(ALL_REGIONS);
    set_customer("");
    run("clear");
  };
  const disabled = () => !live.snapshot()?.ready;
  const manager = () => live.snapshot()?.manager ?? false;
  const hidden = () => {
    const snapshot = live.snapshot();
    return snapshot ? `Hidden: ${snapshot.hiddenRows} rows, ${snapshot.hiddenColumns} columns` : "";
  };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions
          extra={
            <Button disabled={disabled()} onClick={clear} variant="quiet">
              <Icon name="close" />
              Clear view
            </Button>
          }
        >
          <ShowcaseAction
            hint={
              <>
                Or press a filter button in row 1: Excel's AutoFilter, from <b>Data › Filter</b>.
              </>
            }
            label="Filter the queue"
            result={
              <span data-testid="data-visible">
                {live.snapshot()?.visible.toLocaleString() ?? "…"} /{" "}
                {live.snapshot()?.total.toLocaleString() ?? "…"} rows visible
              </span>
            }
          >
            <div class="sw-showcase__try-form">
              <Select
                id="data-region"
                label="Region"
                onChange={(value) => filter(value, customer())}
                options={[
                  { label: "All regions", value: ALL_REGIONS },
                  ...(live.snapshot()?.regions ?? []).map((value) => ({ label: value, value })),
                ]}
                value={region()}
              />
              <input
                aria-label="Customer"
                disabled={disabled()}
                onInput={(event) => filter(region(), event.currentTarget.value)}
                placeholder="Customer: Northstar"
                value={customer()}
              />
            </div>
          </ShowcaseAction>
          <ShowcaseAction
            disabled={disabled()}
            icon="layers"
            label={live.snapshot()?.collapsed ? "Expand rows 2–25" : "Collapse rows 2–25"}
            onClick={() => run("group")}
            result={hidden()}
          />
          <ShowcaseAction
            hint={
              <>
                Select E2, then <b>Data › Data Validation</b> (on phones:{" "}
                <b>Data › Data Tools › Data Validation</b>): a whole number between 1 and 250, with
                a Stop alert. Type 350 in F2 for Freight's Warning alert, or Lost in D2 for Status's
                Information alert.
              </>
            }
            label="Open Data Validation on Units"
          />
          <ShowcaseAction
            hint="Managers may edit locked order IDs; operators may not."
            label="Act as"
          >
            <div aria-label="Acting as" class="sw-data-role" role="group">
              <Button
                aria-pressed={!manager()}
                data-size="sm"
                disabled={disabled()}
                onClick={() => run("operator")}
              >
                Operator
              </Button>
              <Button
                aria-pressed={manager()}
                data-size="sm"
                disabled={disabled()}
                onClick={() => run("manager")}
              >
                Manager
              </Button>
            </div>
          </ShowcaseAction>
        </ShowcaseActions>
      }
      controls={
        <>
          <RuleControls
            disabled={disabled()}
            probe={probe}
            rules={props.rules}
            snapshot={live.snapshot}
          />
          <HideControls disabled={disabled()} run={run} snapshot={live.snapshot} />
        </>
      }
      demo={
        <>
          <div class="sw-showcase__grid" data-testid="data-grid" ref={live.host} />
          <ActionError error={action.error} />
          <p hidden={!(live.snapshot()?.error ?? live.error())} role="alert">
            {live.snapshot()?.error ?? live.error()}
          </p>
        </>
      }
      demoLabel="Dispatch operations"
      demoTitle="Dispatch queue"
    />
  );
}
