import type {
  FamilyId,
  FunctionsScenario,
  FunctionsSnapshot,
} from "@docs/showcases/scenarios/functions.js";
import { createEffect, createSignal, on } from "solid-js";

import { Select } from "../../components/Select.js";
import { ActionError } from "../../lib/use-action.js";
import { ShowcaseAction, ShowcaseActions, ShowcaseStage } from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { Button } from "../ui/Button.js";
import { DemoGrid } from "../ui/feature-controls.js";

/** One family as the try bar shows it. */
export interface FunctionFamilyChoice {
  readonly id: FamilyId;
  readonly label: string;
  readonly summary: string;
  readonly firstInput: { readonly label: string; readonly value: string | number };
  readonly formulaNames: readonly string[];
}

export interface FunctionsStageProps {
  readonly families: readonly FunctionFamilyChoice[];
  /** The family shown before the scenario reports one. */
  readonly firstFamily: FunctionFamilyChoice;
}

const ERROR_VALUE = /^#[A-Z/0!?]+[!?]?$|^#N\/A$/;

/** A typed number stays a number; anything else is text, as a cell entry would be. */
const parsed_input = (text: string) =>
  text.trim() !== "" && Number.isFinite(Number(text)) ? Number(text) : text;

/** The functions showcase's island: one sheet per family, its input and live results. */
export function FunctionsStage(props: FunctionsStageProps) {
  const live = createLiveScenario<FunctionsScenario, FunctionsSnapshot>(() =>
    import("./boot.js").then(
      ({ createFunctionsScenario: create_functions_scenario }) => create_functions_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  const family = () =>
    props.families.find((entry) => entry.id === live.snapshot()?.family) ?? props.firstFamily;
  const results = () => live.snapshot()?.results ?? [];
  const first_result = () => results()[0];
  const [draft, set_draft] = createSignal("");
  // A draft typed for one family's input does not carry over to the next.
  createEffect(
    on(
      () => family().id,
      () => set_draft(""),
    ),
  );

  /** Whether the family's formulas calculated, naming each one that shows an error. */
  const family_result = () => {
    if (results().length === 0) return family().summary;
    const errors = results().filter((result) => ERROR_VALUE.test(result.value));
    if (errors.length === 0) return `${results().length} functions, all calculated`;
    return errors.map((result) => `${result.name} shows ${result.value}`).join(" · ");
  };

  /**
   * Step 2: type an input of the family into B2. On the Links sheet the input
   * lives in another workbook, so the step changes Budget.xlsx and runs
   * Update Values, as a reader would in Excel.
   */
  const input_step = () =>
    family().id === "links"
      ? {
          label: "Change C10 in Budget.xlsx",
          field: "C10 in Budget.xlsx",
          placeholder: String(live.snapshot()?.linkedValue ?? ""),
          submit: "Update Values",
          run: (current: FunctionsScenario) => {
            const value = Number(draft());
            if (!Number.isFinite(value)) throw new Error("C10 in Budget.xlsx takes a number");
            return current.updateLinkedValue(value);
          },
        }
      : {
          label: `Change ${family().firstInput.label.toLowerCase()} in B2`,
          field: `${family().firstInput.label} in B2`,
          placeholder: String(family().firstInput.value),
          submit: "Set B2",
          run: (current: FunctionsScenario) => current.setFirstInput(parsed_input(draft())),
        };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            label="Pick a category"
            result={<span data-testid="functions-family-result">{family_result()}</span>}
          >
            <Select
              disabled={live.scenario() === null}
              id="functions-family"
              label="Category"
              onChange={(value) =>
                void action.run("The family", (current) => current.showFamily(value as FamilyId))
              }
              options={props.families.map((entry) => ({ label: entry.label, value: entry.id }))}
              value={family().id}
            />
          </ShowcaseAction>
          <ShowcaseAction
            label={input_step().label}
            result={
              <>
                {first_result()?.name ?? family().formulaNames[0]} reads it:{" "}
                <span data-testid={`function-result-${first_result()?.name ?? ""}`}>
                  {first_result()?.value ?? "…"}
                </span>
              </>
            }
          >
            <form
              class="sw-showcase__try-form"
              onSubmit={(event) => {
                event.preventDefault();
                const step = input_step();
                void action.run("The input", (current) => step.run(current));
              }}
            >
              <input
                aria-label={input_step().field}
                disabled={action.disabled()}
                onInput={(event) => set_draft(event.currentTarget.value)}
                placeholder={input_step().placeholder}
                value={draft()}
              />
              <Button disabled={action.disabled() || draft().trim() === ""} type="submit">
                {input_step().submit}
              </Button>
            </form>
          </ShowcaseAction>
          <ShowcaseAction
            hint={
              family().id === "links" ? (
                <>
                  Or open <b>Data › Edit Links</b> and press <b>Update Values</b>.
                </>
              ) : family().id === "lookup" ? (
                <>
                  Select a cell of the pivot in K1 to open <b>PivotTable Fields</b>, or right-click
                  it › <b>Show Field List</b>.
                </>
              ) : (
                <>
                  On <b>Links</b>, open <b>Data › Edit Links</b>; on <b>Lookup</b>, select the pivot
                  to open <b>PivotTable Fields</b>.
                </>
              )
            }
            label="Open Excel's panels"
          />
        </ShowcaseActions>
      }
      demo={
        <>
          <DemoGrid host={live.host} label="Function workbook" testId="functions-grid" />
          <ActionError error={action.error() ?? live.error()} />
        </>
      }
      demoLabel="Live function workbook"
    />
  );
}
