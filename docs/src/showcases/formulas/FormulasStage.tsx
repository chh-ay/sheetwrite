import { errorText } from "@docs/lib/errors.js";
import {
  ANALYSIS_SHEET_ID,
  FORMULA_PANELS,
  type FormulaPanel,
  PLAYGROUND,
  PLAYGROUND_EXAMPLE,
} from "@docs/showcases/scenarios/formulas.js";
import { createMemo, createSignal, onCleanup, onMount, Show } from "solid-js";

import { Select } from "../../components/Select.js";
import { ShowcaseAction, ShowcaseActions, ShowcaseStage } from "../layout/ShowcaseLayout.js";
import { flashCells, markCells } from "../lib/grid-view.js";
import { whenNearViewport } from "../lib/near-viewport.js";
import { Button } from "../ui/Button.js";
import type { FormulasWorkbook, Recalc } from "./boot.js";

type GridState = "loading" | "ready" | "error";

/** Each panel's A1 address and the playground's. */
export interface FormulasStageProps {
  readonly addresses: Readonly<Record<string, string>>;
  readonly playgroundAddress: string;
}

/** The formulas showcase's island: the order ledger, its dashboard and the playground. */
export function FormulasStage(props: FormulasStageProps) {
  let host!: HTMLDivElement;
  let formula_host!: HTMLDivElement;
  const [workbook, set_workbook] = createSignal<FormulasWorkbook | null>(null);
  const [state, set_state] = createSignal<GridState>("loading");
  const [error, set_error] = createSignal("");
  const [selected, set_selected] = createSignal<FormulaPanel["id"]>(FORMULA_PANELS[0].id);
  const [promoted, set_promoted] = createSignal(false);
  const [recalc, set_recalc] = createSignal<Recalc | null>(null);
  const [draft, set_draft] = createSignal(PLAYGROUND_EXAMPLE);
  const [playground, set_playground] = createSignal<{ result: string; ms: number } | null>(null);
  const [revision, set_revision] = createSignal(0);

  onMount(() => {
    let disposed = false;
    const stop_waiting = whenNearViewport(host, () => {
      import("./boot.js")
        .then(({ startFormulasWorkbook: start_formulas_workbook }) =>
          start_formulas_workbook(
            host,
            formula_host,
            {
              onFollow: set_selected,
              onActiveSheet: () => set_revision((value) => value + 1),
              onChange: () => set_revision((value) => value + 1),
            },
            () => disposed,
          ),
        )
        .then((started) => {
          if (started === null) return;
          if (disposed) return started.dispose();
          set_workbook(started);
          set_recalc(started.firstRecalc);
          set_state("ready");
        })
        .catch((cause: unknown) => {
          if (disposed) return;
          set_state("error");
          set_error(errorText(cause));
        });
    });
    onCleanup(() => {
      disposed = true;
      stop_waiting();
      workbook()?.dispose();
    });
  });

  const ready = () => state() === "ready";
  const panel = () =>
    FORMULA_PANELS.find((candidate) => candidate.id === selected()) ?? FORMULA_PANELS[0];
  const panel_value = createMemo(() => {
    revision();
    const current = workbook();
    return current === null ? "…" : current.describeResult(panel().row, panel().col);
  });

  /** Selects a recipe's anchor on the Analysis sheet and flashes it, so the jump is visible. */
  const show_panel = (id: string) => {
    const next = FORMULA_PANELS.find((candidate) => candidate.id === id);
    const grid = workbook()?.grid;
    if (!next || !grid) return;
    set_selected(next.id);
    grid.setActiveSheet(ANALYSIS_SHEET_ID);
    const addr = { sheet: ANALYSIS_SHEET_ID, row: next.row, col: next.col };
    grid.setSelection({ kind: "cell", addr });
    grid.scrollToCell(addr);
    flashCells(grid, [{ sheet: ANALYSIS_SHEET_ID, start: addr, end: addr }]);
  };
  const mark_playground = () => {
    const grid = workbook()?.grid;
    if (!grid) return undefined;
    const addr = { sheet: ANALYSIS_SHEET_ID, row: PLAYGROUND.row, col: PLAYGROUND.col };
    return markCells(grid, [{ sheet: ANALYSIS_SHEET_ID, start: addr, end: addr }]);
  };
  const toggle_promotion = () => {
    const result = workbook()?.togglePromotion();
    if (!result) return;
    set_recalc(result);
    set_promoted(workbook()?.promoted() ?? false);
  };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={!ready()}
            hint="+20% units on every APAC order."
            icon="bolt"
            label="Run APAC promotion"
            onClick={toggle_promotion}
            pressed={promoted()}
            primary
            result={
              <span data-testid="formulas-recalc">
                <Show
                  fallback={
                    <Show fallback="Loading the full formula engine…" when={recalc()}>
                      {(current) => (
                        <>
                          {current().ms.toFixed(0)} ms · {current().label}
                          {current().cells > 0
                            ? ` · ${current().cells.toLocaleString("en")} cells`
                            : ""}
                        </>
                      )}
                    </Show>
                  }
                  when={state() === "error"}
                >
                  The engine did not start: {error()}
                </Show>
              </span>
            }
            testId="formulas-promotion"
            title="Recalculate the workbook"
          />
          <ShowcaseAction
            result={
              <>
                {panel().explanation} First value:{" "}
                <span data-testid="formulas-detail-value">{panel_value()}</span>
              </>
            }
            title="Jump to a formula"
          >
            <Select
              disabled={!ready()}
              id="formulas-recipe"
              label="Formula"
              onChange={show_panel}
              options={FORMULA_PANELS.map((candidate) => ({
                label: `${props.addresses[candidate.id]} · ${candidate.title}`,
                value: candidate.id,
              }))}
              value={selected()}
            />
          </ShowcaseAction>
          <ShowcaseAction
            marks={mark_playground}
            result={
              <span data-testid="formulas-draft-result">
                {playground()
                  ? `${playground()?.result} · ${playground()?.ms.toFixed(1)} ms`
                  : "Orders columns A–H: month, region, product, channel, units, price, revenue, order code."}
              </span>
            }
            title={`Write your own formula in ${props.playgroundAddress}`}
          >
            <form
              class="sw-showcase__try-form"
              onSubmit={(event) => {
                event.preventDefault();
                const result = workbook()?.runDraft(draft());
                if (result) set_playground(result);
              }}
            >
              <input
                aria-label={`Formula for ${props.playgroundAddress}`}
                autocomplete="off"
                class="sw-fx-draft"
                data-testid="formulas-draft"
                onInput={(event) => set_draft(event.currentTarget.value)}
                spellcheck={false}
                value={draft()}
              />
              <Button data-testid="formulas-run" disabled={!ready()} type="submit">
                Calculate
              </Button>
            </form>
          </ShowcaseAction>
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
            aria-label="Sales analysis workbook"
            class="sw-showcase__grid"
            data-state={state()}
            data-testid="formulas-grid"
            ref={(element) => {
              host = element;
            }}
            role="group"
          />
        </>
      }
      demoLabel="Live formula workbook"
      demoTitle="Sales analysis.xlsx"
    />
  );
}
