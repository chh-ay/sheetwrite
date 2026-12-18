import type {
  FormulaAssistScenario,
  FormulaAssistSnapshot,
  HelpCellId,
  OpenCellId,
} from "@docs/showcases/scenarios/formula-assist.js";
import { createSignal, onMount, Show } from "solid-js";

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

/** Props of {@link FormulaAssistStage}, from the scenario's data. */
export interface FormulaAssistStageProps {
  /** The open cells' A1 names. */
  readonly cells: Readonly<Record<OpenCellId, string>>;
  /** The help cells' A1 names, and what their steps type. */
  readonly help: Readonly<Record<HelpCellId, { readonly cell: string; readonly typed: string }>>;
  /** What the argument step types after the function's bracket. */
  readonly argumentText: string;
}

/** The keys, as the panel under the grid lists them; `word` is the platform's word key. */
function keys(word: string) {
  return [
    { label: "Tab", value: "Take the whole suggestion" },
    { label: word, value: "Take one word" },
    { label: "Esc", value: "Hide it until you type" },
  ];
}

/** "C14 =SUM(C2:C13) → $326,500", or what the cell is waiting for. */
function filled_text(snapshot: FormulaAssistSnapshot | null, id: OpenCellId, name: string): string {
  const cell = snapshot?.cells[id];
  return cell?.formula ? `${name} ${cell.formula} → ${cell.value}` : `${name} is empty`;
}

/** The formula assist showcase's island: the sales sheet and the steps that fill it. */
export function FormulaAssistStage(props: FormulaAssistStageProps) {
  const live = createLiveScenario<FormulaAssistScenario, FormulaAssistSnapshot>(() =>
    import("./boot.js").then(
      ({ createFormulaAssistScenario: create_formula_assist_scenario }) =>
        create_formula_assist_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  const watching = () => live.snapshot()?.watching ?? false;
  const help = () =>
    live.snapshot()?.help ?? {
      functions: [],
      signature: "",
      argument: "",
      error: "",
      fix: "",
      fixed: "",
    };
  // The ghost takes a word on Control+→ everywhere and also on ⌥→ on Apple
  // platforms, where the label uses the grid's glyphs. The server renders the
  // other platforms' label; the browser corrects it once the island mounts.
  const [word_key, set_word_key] = createSignal("Ctrl+→");
  onMount(() => {
    if (/Mac|iPhone|iPad/.test(navigator.platform)) set_word_key("⌃→ or ⌥→");
  });

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions
          extra={
            <>
              <ControlButton
                disabled={action.disabled() || watching()}
                icon="play"
                onClick={() => void action.run("Watch it", (current) => current.watch())}
                data-testid="formula-assist-watch"
                variant="primary"
              >
                Watch it
              </ControlButton>
              <ControlButton
                disabled={live.scenario() === null}
                icon="undo"
                onClick={() => void action.run("Start over", (current) => current.reset())}
              >
                Start over
              </ControlButton>
              <output class="sw-showcase__try-result" data-testid="formula-assist-saved">
                Keystrokes saved: {live.snapshot()?.keystrokesSaved ?? 0}
              </output>
            </>
          }
        >
          <ShowcaseAction
            disabled={action.disabled() || watching()}
            label={`Click the empty total ${props.cells.total}`}
            onClick={() => void action.run("Select", (current) => current.select("total"))}
            primary
            result={`Selected: ${live.snapshot()?.selected ?? "…"}`}
            title="Select an empty total"
          />
          <ShowcaseAction
            hint={
              <>
                Type <kbd>=</kbd> in the formula bar.
              </>
            }
            result={
              <Show fallback="No suggestion yet" when={live.snapshot()?.suggestion}>
                {(text) => (
                  <span data-testid="formula-assist-suggestion">Suggestion: {text()}</span>
                )}
              </Show>
            }
            title="See the suggestion"
          />
          <ShowcaseAction
            disabled={action.disabled() || watching()}
            hint={
              <>
                Then <kbd>Enter</kbd>.
              </>
            }
            label="Press Tab to accept"
            onClick={() => void action.run("Tab", (current) => current.pressTab())}
            result={filled_text(live.snapshot(), "total", props.cells.total)}
            testId="formula-assist-tab"
            title="Accept it"
          />
          <ShowcaseAction
            disabled={action.disabled() || watching()}
            label={`Type ${props.help.average.typed} in ${props.help.average.cell}`}
            onClick={() =>
              void action.run("Function list", (current) => current.typeFunctionStart())
            }
            result={
              <span data-testid="formula-assist-functions">
                {help().functions.length > 0
                  ? `List: ${help().functions.join(", ")}`
                  : "No list yet"}
              </span>
            }
            testId="formula-assist-type-start"
            title="List the functions that match"
          />
          <ShowcaseAction
            disabled={action.disabled() || watching()}
            hint={
              <>
                The argument you are typing is in bold. Then <kbd>Enter</kbd>.
              </>
            }
            label={`Press Tab, then type ${props.argumentText}`}
            onClick={() => void action.run("Arguments", (current) => current.typeArguments())}
            result={
              <span data-testid="formula-assist-arguments">
                {help().argument === ""
                  ? "No guide yet"
                  : `${help().signature}, now at ${help().argument}`}
              </span>
            }
            testId="formula-assist-type-arguments"
            title="Follow the argument guide"
          />
          <ShowcaseAction
            disabled={action.disabled() || watching()}
            label={`Type ${props.help.check.typed} in ${props.help.check.cell}`}
            onClick={() => void action.run("Typo", (current) => current.typeTypo())}
            result={
              <span data-testid="formula-assist-error">
                {help().error === "" ? "No error yet" : `${help().error} ${help().fix}`}
              </span>
            }
            testId="formula-assist-type-typo"
            title="Misspell a function"
          />
          <ShowcaseAction
            disabled={action.disabled() || watching()}
            hint={
              <>
                Then <kbd>Enter</kbd>.
              </>
            }
            label="Press Tab to take the fix"
            onClick={() => void action.run("Fix", (current) => current.takeFix())}
            result={
              <span data-testid="formula-assist-fixed">
                {help().fixed === "" ? "Not fixed yet" : `Now ${help().fixed}`}
              </span>
            }
            testId="formula-assist-take-fix"
            title="Take the fix"
          />
        </ShowcaseActions>
      }
      controls={
        <ShowcaseControlGroup
          description={`Excel's own keys keep working; these act only while a suggestion shows. ${props.cells.running} waits for a running total too.`}
          title="Keys"
        >
          <ShowcaseReadout items={keys(word_key())} />
          <ActionError error={action.error()} />
        </ShowcaseControlGroup>
      }
      demo={
        <>
          <DemoGrid host={live.host} label="Sales workbook" testId="formula-assist-grid" />
          <ActionError error={live.error()} />
        </>
      }
      demoLabel="Live sales sheet with formula assist"
    />
  );
}
