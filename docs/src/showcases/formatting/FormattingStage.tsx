import { errorText } from "@docs/lib/errors.js";
import { EMPHASIS, TARGET_FONT } from "@docs/showcases/scenarios/formatting.js";
import { createSignal, onCleanup, onMount } from "solid-js";

import { Select } from "../../components/Select.js";
import { ActionError, useAction } from "../../lib/use-action.js";
import { ShowcaseAction, ShowcaseActions, ShowcaseStage } from "../layout/ShowcaseLayout.js";
import { whenNearViewport } from "../lib/near-viewport.js";
import type { FormattingBudget } from "./boot.js";
import { roundTripReport, setRoundTripReport } from "./store.js";

/** A family no browser has, to show the fallback to the theme font. */
export const UNAVAILABLE_FONT = "Northstar Unavailable Font";
export const FONT_FAMILIES = ["Arial", "Georgia", "Courier New", UNAVAILABLE_FONT] as const;

/** Props of {@link FormattingStage}, from the scenario's checked data. */
export interface FormattingStageProps {
  readonly formats: readonly { readonly label: string; readonly code: string }[];
}

/** The formatting showcase's island: the budget, its style steps and the XLSX proof. */
export function FormattingStage(props: FormattingStageProps) {
  let host!: HTMLDivElement;
  let formula_host!: HTMLDivElement;
  const [budget, set_budget] = createSignal<FormattingBudget | null>(null);
  const [status, set_status] = createSignal("Loading the budget…");
  const [boot_error, set_boot_error] = createSignal<string | null>(null);
  const [emphasised, set_emphasised] = createSignal(false);
  const [format, set_format] = createSignal("$#,##0.00");
  const [font, set_font] = createSignal<string>(TARGET_FONT);
  const action = useAction();

  onMount(() => {
    let disposed = false;
    const stop_waiting = whenNearViewport(host, () => {
      import("./boot.js")
        .then(({ startFormattingBudget: start_formatting_budget }) =>
          start_formatting_budget(host, formula_host),
        )
        .then((started) => {
          if (disposed) return started.dispose();
          set_budget(started);
          set_status("Ready · editing B3:C3");
        })
        .catch((cause: unknown) => {
          if (!disposed) set_boot_error(errorText(cause));
        });
    });
    onCleanup(() => {
      disposed = true;
      stop_waiting();
      budget()?.dispose();
    });
  });

  const start =
    (guarded: typeof action.run) => (command: (current: FormattingBudget) => unknown) => {
      void guarded(
        () => {
          const current = budget();
          if (!current) throw new Error("The budget is not ready yet");
          setRoundTripReport(null);
          return command(current);
        },
        (cause) => `Formatting action failed: ${errorText(cause)}`,
      );
    };
  const run = start(action.run);
  // A pick from a list made during the round trip runs after it.
  const choose = start(action.runLatest);
  const disabled = () => budget() === null || action.pending;
  const format_label = () =>
    props.formats.find((option) => option.code === format())?.label ?? format();
  const report = roundTripReport;

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={disabled()}
            icon="sparkle"
            label="Bold, fill and outline B3:C3"
            marks={() => budget()?.markTarget()}
            onClick={() =>
              run((current) => {
                current.styleTarget(EMPHASIS);
                set_emphasised(true);
                set_status("Emphasis applied · B3:C3");
              })
            }
            primary
            result={emphasised() ? "Bold, green fill, mixed borders" : ""}
            testId="formatting-emphasis"
            title="Style a range"
          />
          <ShowcaseAction
            marks={() => budget()?.markTarget()}
            result={`B3 as ${format_label()}`}
            title="Pick a number format"
          >
            <Select
              disabled={budget() === null}
              id="formatting-format"
              label="Number format"
              onChange={(code) =>
                choose((current) => {
                  current.styleTarget({ numberFormat: { code } });
                  set_format(code);
                  set_status(`${format_label()} applied · B3:C3`);
                })
              }
              options={props.formats.map((option) => ({ label: option.label, value: option.code }))}
              value={format()}
            />
          </ShowcaseAction>
          <ShowcaseAction
            disabled={disabled()}
            icon="table"
            label="Format Cells (Ctrl+1)"
            onClick={() => run((current) => current.formatTarget())}
            result="Number, Alignment, Font, Border and Fill, as in Excel; ⌘1 on a Mac"
            testId="formatting-format-cells"
            title="Open the Format Cells dialog"
          />
          <ShowcaseAction
            marks={() => budget()?.markTarget()}
            result={
              font() === UNAVAILABLE_FONT
                ? "Not installed: the theme font stands in"
                : `B3:C3 in ${font()}`
            }
            title="Pick a font"
          >
            <Select
              disabled={budget() === null}
              id="formatting-font"
              label="Font"
              onChange={(family) =>
                choose((current) => {
                  current.styleTarget({ font: { name: family } });
                  set_font(family);
                  set_status(`${family} applied · B3:C3`);
                })
              }
              options={FONT_FAMILIES.map((family) => ({
                label: family === UNAVAILABLE_FONT ? "A font no one has" : family,
                value: family,
              }))}
              value={font()}
            />
          </ShowcaseAction>
          <ShowcaseAction
            disabled={disabled()}
            icon="refresh"
            label="Save and reopen as .xlsx"
            onClick={() =>
              run(async (current) => {
                setRoundTripReport(await current.roundTrip());
              })
            }
            result={
              <span data-testid="formatting-roundtrip">
                {report()
                  ? `${report()?.differences.length === 0 ? "Verified" : "Mismatch"} · ${report()?.checkedCells} cells · ${report()?.byteLength.toLocaleString("en-US")} bytes · ${report()?.differences.length} differences`
                  : "Compares every cell's style after the round trip"}
              </span>
            }
            testId="formatting-roundtrip-run"
            title="Save the file and reopen it"
          />
        </ShowcaseActions>
      }
      demo={
        <>
          <div
            class="sw-showcase__formula-row"
            ref={(element) => {
              formula_host = element;
            }}
          />
          <div
            aria-label="Operating budget"
            class="sw-showcase__grid"
            ref={(element) => {
              host = element;
            }}
            role="group"
          />
          <p class="sw-formatting-caption">
            Negative variance is highlighted by a live conditional rule. Edit the actuals to change
            it.
          </p>
          <ActionError error={boot_error() ?? action.error} />
        </>
      }
      demoActions={
        <span class="sw-formatting-status" data-testid="formatting-status" role="status">
          {status()}
        </span>
      }
      demoLabel="Live budget"
      demoTitle="Northstar / Finance"
    />
  );
}
