import type { DashboardScenario, DashboardSnapshot } from "@docs/showcases/scenarios/dashboards.js";
import { createEffect } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { Button } from "../ui/Button.js";
import { DemoGrid } from "../ui/feature-controls.js";
import { setItemCount } from "./item-count.js";

/** Sheet rows that hold the nine dashboard rows the starting items fill. */
const GRID_ROWS = 18;

export interface DashboardsStageProps {
  /** The region the slicer button keeps. */
  readonly firstRegion: string;
}

/** The dashboards showcase's island: the dashboard sheet, its slicer and its saved layout. */
export function DashboardsStage(props: DashboardsStageProps) {
  const live = createLiveScenario<DashboardScenario, DashboardSnapshot>(() =>
    import("./boot.js").then(
      ({ createDashboardScenario: create_dashboard_scenario }) => create_dashboard_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  createEffect(() => setItemCount(live.snapshot()?.items.length ?? null));
  const place_of = (id: string) =>
    live.snapshot()?.items.find((item) => item.id === id)?.place ?? "";

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions
          extra={
            <Button
              disabled={action.disabled()}
              onClick={() => void action.run("Undo", (current) => current.undo())}
            >
              <Icon name="undo" />
              Undo
            </Button>
          }
        >
          <ShowcaseAction
            disabled={action.disabled()}
            icon="filter"
            label={`Keep only ${props.firstRegion}`}
            onClick={() => void action.run("The slicer", (current) => current.keepFirstRegion())}
            primary
            result={
              <>
                Region:{" "}
                <span data-testid="dashboard-region-selection">
                  {live.snapshot()?.regionSelection ?? "Every region"}
                </span>
              </>
            }
            title="Filter with a slicer"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="layers"
            label="Swap the chart and the pivot"
            onClick={() => void action.run("The swap", (current) => current.swapChartAndPivot())}
            result={place_of("region-chart") === "" ? "" : `Chart at ${place_of("region-chart")}`}
            title="Move two items"
          />
          <ShowcaseAction
            disabled={action.disabled() || (live.snapshot()?.hasProductPivot ?? true)}
            icon="plus"
            label="Add a product pivot"
            onClick={() => void action.run("The new pivot", (current) => current.addProductPivot())}
            result={`${live.snapshot()?.items.length ?? "…"} items`}
            title="Add an item"
          />
          <ShowcaseAction
            hint="Drag an item's header to move it, or its corner to resize it."
            title="Arrange by hand"
          />
        </ShowcaseActions>
      }
      controls={
        <ShowcaseControlGroup
          description="Each item's place on the twelve-column grid, as the workbook saves it."
          title="Saved layout"
        >
          <ShowcaseReadout
            items={(live.snapshot()?.items ?? []).map((item) => ({
              label: item.label,
              value: (
                <span data-testid={`dashboard-item-${item.id}`}>
                  {item.selected === null ? item.place : `${item.place} · ${item.selected}`}
                </span>
              ),
            }))}
          />
        </ShowcaseControlGroup>
      }
      demo={
        <>
          <DemoGrid
            host={live.host}
            label="Sales dashboard workbook"
            rows={GRID_ROWS}
            testId="dashboard-grid"
          />
          <ActionError error={live.error() ?? action.error()} />
        </>
      }
      demoLabel="Live dashboard"
    />
  );
}
