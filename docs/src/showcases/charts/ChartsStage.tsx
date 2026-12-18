import type {
  ChartsScenario,
  ChartsSnapshot,
  ChartTypeId,
  LegendId,
  RoundTrip,
} from "@docs/showcases/scenarios/charts.js";
import { Show } from "solid-js";

import { Select } from "../../components/Select.js";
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
import { ControlButton, DemoGrid } from "../ui/feature-controls.js";

interface Choice<Id extends string> {
  readonly value: Id;
  readonly label: string;
}

/** Props of {@link ChartsStage}, from the scenario's data. */
export interface ChartsStageProps {
  /** Each type's short name for the select, and Excel's name for it. */
  readonly types: readonly (Choice<ChartTypeId> & { readonly excel: string })[];
  readonly legends: readonly Choice<LegendId>[];
  /** The edited cell, such as "North, Jun (B7)", and what the edit adds. */
  readonly edit: { readonly cell: string; readonly label: string; readonly step: number };
  /** The fixed value axis, as "0 to 300, every 50". */
  readonly fixedAxis: string;
  /** The state before the grid is ready, so the controls read their first values. */
  readonly pending: ChartsSnapshot;
}

/**
 * Sheet rows the grid shows: the table and the chart beside it on a wide
 * screen, or the table and the chart under it on a phone, with no band of
 * empty rows under them (scenarios/charts.ts places the chart).
 */
const GRID_ROWS = 16;

function round_trip_text(result: RoundTrip | null): string {
  if (result === null) return "Not saved yet";
  const size = `${(result.bytes / 1024).toFixed(1)} KB`;
  return result.changed.length === 0
    ? `Opened again from ${size}: the chart came back as it was saved`
    : `Opened again from ${size}; changed: ${result.changed.join(", ")}`;
}

/** The charts showcase's island: the sales sheet, its chart and the steps that change it. */
export function ChartsStage(props: ChartsStageProps) {
  const live = createLiveScenario<ChartsScenario, ChartsSnapshot>(() =>
    import("./boot.js").then(
      ({ createChartsScenario: create_charts_scenario }) => create_charts_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  const snapshot = () => live.snapshot() ?? props.pending;
  const type = () => props.types.find((entry) => entry.value === snapshot().type);
  // A data table and fixed bounds need axes: the radar has none, and a 100%
  // chart's axis is always 0% to 100%.
  const has_axes = () => snapshot().type !== "radar";
  const fixed_axis_applies = () => has_axes() && snapshot().type !== "percent";

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions
          extra={
            <ControlButton
              disabled={action.disabled()}
              icon="undo"
              onClick={() => void action.run("Start over", (current) => current.reset())}
            >
              Start over
            </ControlButton>
          }
        >
          <ShowcaseAction
            disabled={action.disabled()}
            hint={<>Or type over any number in the table.</>}
            label={`Add ${props.edit.step} to ${props.edit.label}`}
            onClick={() => void action.run("Edit", (current) => current.editSales())}
            result={
              <Show fallback={`${props.edit.cell} feeds the chart`} when={snapshot().edit}>
                {(edit) => (
                  <span data-testid="charts-edit">
                    {props.edit.cell}: {edit().before} → {edit().after}; the chart redrew
                  </span>
                )}
              </Show>
            }
            testId="charts-edit-button"
          />
          <ShowcaseAction label="Change the chart type" result={`In Excel: ${type()?.excel ?? ""}`}>
            <div class="sw-showcase__try-form">
              <Select
                disabled={live.scenario() === null}
                id="charts-type"
                label="Chart type"
                onChange={(value) =>
                  void action.run("Chart type", (current) => current.setType(value as ChartTypeId))
                }
                options={props.types}
                value={snapshot().type}
              />
            </div>
          </ShowcaseAction>
          <ShowcaseAction
            hint={has_axes() ? undefined : "A radar chart has no data table."}
            label="Add chart elements"
          >
            <div aria-label="Chart elements" class="sw-showcase__try-form" role="group">
              <Button
                aria-pressed={snapshot().labels}
                data-size="sm"
                data-testid="charts-labels"
                disabled={action.disabled()}
                onClick={() =>
                  void action.run("Data labels", (current) => current.setLabels(!snapshot().labels))
                }
              >
                Data labels
              </Button>
              <Button
                aria-pressed={snapshot().table && has_axes()}
                data-size="sm"
                data-testid="charts-table"
                disabled={action.disabled() || !has_axes()}
                onClick={() =>
                  void action.run("Data table", (current) => current.setTable(!snapshot().table))
                }
              >
                Data table
              </Button>
            </div>
          </ShowcaseAction>
          <ShowcaseAction label="Move the legend">
            <div class="sw-showcase__try-form">
              <Select
                disabled={live.scenario() === null}
                id="charts-legend"
                label="Legend"
                onChange={(value) =>
                  void action.run("Legend", (current) => current.setLegend(value as LegendId))
                }
                options={props.legends}
                value={snapshot().legend}
              />
            </div>
          </ShowcaseAction>
          <ShowcaseAction
            hint={
              <>
                Or select the chart, then <b>Chart Design › Add Chart Element</b>, or double-click
                it to format any part.
              </>
            }
            label="Set the axis bounds"
            result={
              fixed_axis_applies()
                ? snapshot().fixedAxis
                  ? `Value axis: ${props.fixedAxis}`
                  : "Value axis: automatic"
                : "This type keeps its own axis"
            }
          >
            <div class="sw-showcase__try-form">
              <Button
                aria-pressed={snapshot().fixedAxis && fixed_axis_applies()}
                data-size="sm"
                data-testid="charts-axis"
                disabled={action.disabled() || !fixed_axis_applies()}
                onClick={() =>
                  void action.run("Axis", (current) => current.setFixedAxis(!snapshot().fixedAxis))
                }
              >
                {props.fixedAxis}
              </Button>
            </div>
          </ShowcaseAction>
          <ShowcaseAction
            disabled={action.disabled()}
            hint="The file is written and read here, in your browser."
            label="Save as .xlsx and open it again"
            onClick={() => void action.run("Save and open", (current) => current.roundTrip())}
            result={
              <span data-testid="charts-round-trip">{round_trip_text(snapshot().roundTrip)}</span>
            }
            testId="charts-round-trip-button"
          />
        </ShowcaseActions>
      }
      controls={
        <ShowcaseControlGroup
          description="What the chart holds now. Every part is saved in the .xlsx file."
          title="The chart"
        >
          <ShowcaseReadout
            items={[
              { label: "Type", value: type()?.excel ?? "" },
              {
                label: "Elements",
                value:
                  [
                    snapshot().labels ? "data labels" : "",
                    snapshot().table && has_axes() ? "data table" : "",
                  ]
                    .filter(Boolean)
                    .join(", ") || "none",
              },
              {
                label: "Legend",
                value:
                  props.legends.find((legend) => legend.value === snapshot().legend)?.label ?? "",
              },
            ]}
          />
          <ActionError error={action.error()} />
        </ShowcaseControlGroup>
      }
      demo={
        <>
          <DemoGrid
            host={live.host}
            label="Sales workbook with a chart"
            rows={GRID_ROWS}
            testId="charts-grid"
          />
          <ActionError error={live.error()} />
        </>
      }
      demoLabel="Live sales sheet with a chart"
      demoTitle="Sales by region"
    />
  );
}
