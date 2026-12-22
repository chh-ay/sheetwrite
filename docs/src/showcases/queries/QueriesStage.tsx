import type {
  FormulaChange,
  QueriesScenario,
  QueriesSnapshot,
} from "@docs/showcases/scenarios/queries.js";

import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { ControlButton, DemoGrid } from "../ui/feature-controls.js";

export interface QueriesStageProps {
  /** Orders each "new orders" press adds to the feed. */
  readonly batchRows: number;
  /** The query the first step opens. */
  readonly queryName: string;
}

/** "Orders counted: 1,200 → 2,000", once the step ran. */
function change_text(change: FormulaChange | null | undefined, fallback: string): string {
  return change ? `${change.label}: ${change.before} → ${change.after}` : fallback;
}

function statuses_text(snapshot: QueriesSnapshot | null): string {
  if (snapshot === null) return "…";
  if (snapshot.shippedOnly) return "Filter step keeps Shipped only";
  return snapshot.definitionChanged
    ? "All statuses saved; Refresh all applies it"
    : "All statuses, in the tables";
}

/** The queries showcase's island: the report workbook, its saved queries and refresh. */
export function QueriesStage(props: QueriesStageProps) {
  const live = createLiveScenario<QueriesScenario, QueriesSnapshot>(() =>
    import("./boot.js").then(
      ({ createQueriesScenario: create_queries_scenario }) => create_queries_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  const busy = () => action.disabled() || (live.snapshot()?.refreshing ?? true);

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions
          extra={
            <ControlButton
              disabled={busy()}
              icon="undo"
              onClick={() => void action.run("Undo", (current) => current.undo())}
            >
              Undo
            </ControlButton>
          }
        >
          <ShowcaseAction
            disabled={busy()}
            label={`Open the ${props.queryName} query`}
            onClick={() => void action.run("Open", (current) => current.openRegionTotals())}
            primary
            result={
              live.snapshot()?.editing
                ? `Editing ${live.snapshot()?.editing}: source and steps in the panel`
                : "Opens it in Queries & Connections, or press Edit there"
            }
            testId="queries-open"
            title="Open a saved query"
          />
          <ShowcaseAction
            disabled={busy() || live.snapshot()?.shippedOnly === false}
            hint="Or remove the Filter rows step, then Save."
            label="Change a step: show all statuses"
            onClick={() =>
              void action.run("The step change", (current) => current.showAllStatuses())
            }
            result={statuses_text(live.snapshot())}
            testId="queries-all-statuses"
            title="Edit its steps"
          />
          <ShowcaseAction
            disabled={busy()}
            label="Refresh all"
            onClick={() => void action.run("Refresh All", (current) => current.refreshAll())}
            result={
              <span data-testid="queries-refresh-change">
                {change_text(live.snapshot()?.refreshChange, "Changed cells light up on the sheet")}
              </span>
            }
            testId="queries-refresh"
            title="Refresh the results"
          />
          <ShowcaseAction
            disabled={busy()}
            label={`Add ${props.batchRows.toLocaleString("en")} new orders, then refresh`}
            onClick={() =>
              void action.run("New orders", (current) => current.addOrdersAndRefresh())
            }
            result={
              <span data-testid="queries-orders-change">
                {change_text(
                  live.snapshot()?.ordersChange,
                  `${live.snapshot()?.feedRows.toLocaleString("en") ?? "…"} orders in the feed`,
                )}
              </span>
            }
            testId="queries-new-orders"
            title="Feed it new data"
          />
        </ShowcaseActions>
      }
      controls={
        <ShowcaseControlGroup
          description="The Report formulas read the output tables by name. Undo restores the written values without another source load."
          title="Formulas on the Report sheet"
        >
          <ShowcaseReadout
            items={[
              ...(live.snapshot()?.formulas ?? []).map((formula) => ({
                label: formula.label,
                value: (
                  <span data-testid={`queries-formula-${formula.label}`}>{formula.value}</span>
                ),
              })),
              {
                label: "Source loads",
                value: <span data-testid="queries-fetches">{live.snapshot()?.fetches ?? 0}</span>,
              },
            ]}
          />
          <ActionError error={action.error()} />
        </ShowcaseControlGroup>
      }
      demo={
        <>
          <DemoGrid host={live.host} label="Report workbook" testId="queries-grid" />
          <ActionError error={live.error()} />
        </>
      }
      demoLabel="Live query workbook"
    />
  );
}
