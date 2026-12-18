import type {
  DataModelScenario,
  DataModelSnapshot,
  RowFieldId,
} from "@docs/showcases/scenarios/data-model.js";
import type { RelationshipStatus } from "@sheetwrite/core";
import { For } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
  ShowcaseStatus,
  type ShowcaseStatusTone,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { Button } from "../ui/Button.js";
import { DemoGrid } from "../ui/feature-controls.js";
import { RadioGroup } from "../ui/RadioGroup.js";

export interface DataModelStageProps {
  /** The panel before the grid is ready. */
  readonly pending: DataModelSnapshot;
  readonly rowFields: readonly { readonly value: RowFieldId; readonly label: string }[];
  readonly unknownProduct: string;
  /** The DAX measure the reader adds: its name and formula. */
  readonly shareMeasure: { readonly name: string; readonly formula: string };
}

/** What a relationship's key check means for the reader, and how loudly to say it. */
function key_status(status: RelationshipStatus): { tone: ShowcaseStatusTone; text: string } {
  switch (status.status) {
    case "ok":
      return status.unmatched === 0
        ? { tone: "ok", text: "Keys match" }
        : { tone: "warn", text: `${status.unmatched} order without a match` };
    case "duplicateKey":
      return { tone: "error", text: "A lookup key repeats" };
    case "typeMismatch":
      return { tone: "error", text: "Key types differ" };
    case "missingTable":
    case "missingColumn":
      return { tone: "error", text: "A table or column is gone" };
    case "unavailable":
      return { tone: "neutral", text: "Checking…" };
  }
}

/** The data model showcase's island: three related tables, their pivot and its reads. */
export function DataModelStage(props: DataModelStageProps) {
  const live = createLiveScenario<DataModelScenario, DataModelSnapshot>(() =>
    import("./boot.js").then(
      ({ createDataModelScenario: create_data_model_scenario }) => create_data_model_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  const snapshot = () => live.snapshot() ?? props.pending;
  // Both key steps break the Orders → Products relationship; its check is their result.
  const products_check = () => {
    const [products] = snapshot().relationships;
    return products === undefined ? "" : `Products: ${key_status(products.status).text}`;
  };
  const [grand_total] = props.pending.reads;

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
            result={
              grand_total === undefined
                ? ""
                : `${grand_total.label} ${snapshot().reads[0]?.value ?? ""}`
            }
            title="Group the pivot by another table"
          >
            <RadioGroup
              disabled={action.disabled()}
              label="Pivot rows"
              onChange={(value) =>
                void action.run("The pivot change", (current) => current.setRowField(value))
              }
              options={props.rowFields}
              value={snapshot().rowField}
            />
          </ShowcaseAction>
          <ShowcaseAction
            disabled={action.disabled() || snapshot().shareAdded}
            hint={<code>{props.shareMeasure.formula}</code>}
            icon="plus"
            label={`Add the measure ${props.shareMeasure.name}`}
            onClick={() =>
              void action.run("The new measure", (current) => current.addShareMeasure())
            }
            primary
            result={
              snapshot().shareAdded
                ? `The pivot has a ${props.shareMeasure.name} column; the total is 100%`
                : "Not added yet"
            }
            testId="model-add-measure"
            title="Add a measure"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            hint="The panel lists the tables and how their keys relate."
            icon="link"
            label="Open Data › Relationships"
            onClick={() =>
              void action.run("Relationships", (current) => current.openRelationships())
            }
            title="See how the tables relate"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="key"
            label="Repeat a product ID"
            onClick={() =>
              void action.run("The key change", (current) => current.duplicateProductKey())
            }
            result={products_check()}
            title="Break a key"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="warning"
            label={`Order product ${props.unknownProduct}`}
            onClick={() => void action.run("The order change", (current) => current.orphanOrder())}
            title="Order a product that does not exist"
          />
        </ShowcaseActions>
      }
      controls={
        <>
          <ShowcaseControlGroup
            description="Orders point at Products and Regions by key. The engine checks the keys after every change; Data › Relationships in the ribbon lists them."
            title="Relationships"
          >
            <ul class="sw-feature-statuses">
              <For each={snapshot().relationships}>
                {(reading) => (
                  <li data-testid={`model-relationship-${reading.id}`}>
                    <code>{reading.label}</code>
                    <ShowcaseStatus tone={key_status(reading.status).tone}>
                      {key_status(reading.status).text}
                    </ShowcaseStatus>
                  </li>
                )}
              </For>
            </ul>
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description="GETPIVOTDATA in column H reads the grand totals by data field name."
            title="Formulas that read the pivot"
          >
            <ShowcaseReadout
              items={snapshot().reads.map((read) => ({
                label: read.label,
                value: <span data-testid={`model-read-${read.label}`}>{read.value}</span>,
              }))}
            />
          </ShowcaseControlGroup>
        </>
      }
      demo={
        <>
          <DemoGrid host={live.host} label="Data model workbook" testId="model-grid" />
          <ActionError error={live.error() ?? action.error()} />
        </>
      }
      demoLabel="Live data model workbook"
    />
  );
}
