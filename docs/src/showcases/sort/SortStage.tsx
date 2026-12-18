import type { SortId, SortScenario, SortSnapshot } from "@docs/showcases/scenarios/sort.js";

import { ActionError } from "../../lib/use-action.js";
import { ShowcaseAction, ShowcaseActions, ShowcaseStage } from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { DemoGrid } from "../ui/feature-controls.js";

/** One sort the try bar runs, by its id in the scenario. */
export interface SortChoice {
  readonly id: SortId;
  readonly label: string;
}

/** Props of {@link SortStage}, from the scenario's data. */
export interface SortStageProps {
  /** The sort the view-only step applies. */
  readonly viewSort: SortChoice;
  /** The sort the in-place step applies. */
  readonly cellSort: SortChoice;
  readonly orderCount: number;
}

/** One Watch formula's value, by its label, with a test id. */
function watch_value(snapshot: SortSnapshot | null, label: string) {
  const value = snapshot?.watch.find((reading) => reading.label === label)?.value ?? "…";
  return <span data-testid={`sort-watch-${label}`}>{value}</span>;
}

/** The sort showcase's island: the order list, its sorts and what the formulas read. */
export function SortStage(props: SortStageProps) {
  const live = createLiveScenario<SortScenario, SortSnapshot>(() =>
    import("./boot.js").then(
      ({ createSortScenario: create_sort_scenario }) => create_sort_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  const view_sorted = () => (live.snapshot()?.viewSort ?? null) !== null;
  const moved = () => live.snapshot()?.movedRows ?? 0;

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={action.disabled()}
            hint={`By ${props.viewSort.label}.`}
            icon="eye"
            label="Sort the view"
            onClick={() =>
              void action.run("View sort", (current) =>
                view_sorted() ? current.clearViewSort() : current.sortView(props.viewSort.id),
              )
            }
            pressed={view_sorted()}
            primary
            result={
              <>
                Row 1 holds {watch_value(live.snapshot(), "Order in row 1")}
                {view_sorted() ? ": the view moved, the cells did not" : ""}
              </>
            }
            testId="sort-view"
            title="Sort without moving cells"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            hint={`By ${props.cellSort.label}.`}
            icon="sort-desc"
            label="Sort the cells"
            onClick={() =>
              void action.run("Sort", (current) => current.sortInPlace(props.cellSort.id))
            }
            result={
              moved() === 0
                ? "Cells in their original rows"
                : `${moved()} of ${props.orderCount} orders on new rows; one Undo puts them back`
            }
            testId="sort-cells"
            title="Sort the cells themselves"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="layers"
            label="Data › Custom Sort"
            onClick={() => void action.run("Custom Sort", (current) => current.openCustomSort())}
            result="Sort by Column B, press Add Level, then by Column C, then OK"
            testId="sort-custom"
            title="Sort by two columns"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="function"
            label="Show the Watch sheet"
            onClick={() => void action.run("Watch", (current) => current.toggleWatch())}
            pressed={live.snapshot()?.watchShown ?? false}
            result={
              <>
                Revenue in row 1 {watch_value(live.snapshot(), "Revenue in row 1")} · largest order{" "}
                {watch_value(live.snapshot(), "Largest order")}
              </>
            }
            testId="sort-watch"
            title="Check the formulas that read row 1"
          />
        </ShowcaseActions>
      }
      demo={
        <>
          <DemoGrid host={live.host} label="Orders workbook" testId="sort-grid" />
          <ActionError error={action.error() ?? live.error()} />
        </>
      }
      demoLabel="Live order list"
    />
  );
}
