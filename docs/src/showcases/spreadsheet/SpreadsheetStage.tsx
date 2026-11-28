import { errorText } from "@docs/lib/errors.js";
import type { Grid } from "@sheetwrite/core";
import { createSignal, For, onCleanup, onMount } from "solid-js";

import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseKeys,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { whenNearViewport } from "../lib/near-viewport.js";
import type { SpreadsheetScenario, SpreadsheetTotals } from "../scenarios/spreadsheet.js";
import { Button } from "../ui/Button.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
  }
}

/** Widths for the fold demo: Excel's ribbon at a laptop width, then a narrow window. */
const WIDTHS = [
  { id: "wide", label: "Wide", width: null },
  { id: "narrow", label: "Narrow", width: 640 },
] as const;
type WidthId = (typeof WIDTHS)[number]["id"];

/** The ribbon's keyboard model, as the shell implements it. */
const KEYS = [
  { keys: ["Tab"], does: "Reach the ribbon tabs" },
  { keys: ["←", "→"], does: "Move between tabs" },
  { keys: ["Esc"], does: "Return to the grid" },
] as const;

/** Props of {@link SpreadsheetStage}, from the page's checked data. */
export interface SpreadsheetStageProps {
  /** The last row of the Sales sheet's order table, for the AutoSum step. */
  readonly salesLastRow: number;
}

/** The spreadsheet showcase's island: the shell around one grid, and its try bar. */
export function SpreadsheetStage(props: SpreadsheetStageProps) {
  let host!: HTMLDivElement;
  const [error, set_error] = createSignal<string | null>(null);
  const [scenario, set_scenario] = createSignal<SpreadsheetScenario | null>(null);
  const [totals, set_totals] = createSignal<SpreadsheetTotals>({ autoSum: "", summary: "" });
  const [width, set_width] = createSignal<WidthId>("wide");

  onMount(() => {
    let disposed = false;
    let dispose: (() => void) | undefined;
    const stop_waiting = whenNearViewport(host, () => {
      import("./boot.js")
        .then(({ createSpreadsheetScenario: create_spreadsheet_scenario }) => {
          if (disposed) return;
          const created = create_spreadsheet_scenario(host);
          let stop_change: (() => void) | undefined;
          dispose = () => {
            stop_change?.();
            created.dispose();
            delete window.__sheetwriteSpreadsheetGrid;
          };
          return created.ready.then(() => {
            if (disposed) return;
            const grid = created.grid();
            if (grid) {
              window.__sheetwriteSpreadsheetGrid = grid;
              stop_change = grid.on("change", () => set_totals(created.totals()));
            }
            set_totals(created.totals());
            set_scenario(created);
          });
        })
        .catch((cause: unknown) => {
          if (!disposed) set_error(errorText(cause));
        });
    });
    onCleanup(() => {
      disposed = true;
      stop_waiting();
      dispose?.();
    });
  });

  const ready = () => scenario() !== null;
  const frame_width = () => WIDTHS.find((option) => option.id === width())?.width ?? null;
  const select_revenue = () => {
    scenario()?.selectRevenue();
    // AutoSum is the next click; the grid keeps focus for the keyboard too.
    host.querySelector<HTMLElement>(".sheetwrite")?.focus();
  };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={!ready()}
            hint={`then Home › AutoSum writes G${props.salesLastRow + 1}.`}
            icon="sheet"
            label="Select the revenue column"
            onClick={select_revenue}
            result={totals().autoSum === "" ? "" : `Total ${totals().autoSum}`}
          />
          <ShowcaseAction
            hint="Type a new unit price in column F."
            label="Change a price"
            result={totals().summary === "" ? "" : `Summary total ${totals().summary}`}
          />
          <ShowcaseAction
            hint="Right-click a cell, then Insert › Row above. Undo removes it."
            label="Insert a row"
          />
          <ShowcaseAction label="Narrow the window">
            <div aria-label="Window width" class="sw-spreadsheet-widths" role="group">
              <For each={WIDTHS}>
                {(option) => (
                  <Button
                    aria-pressed={width() === option.id}
                    data-size="sm"
                    disabled={!ready()}
                    onClick={() => set_width(option.id)}
                    variant="quiet"
                  >
                    {option.label}
                  </Button>
                )}
              </For>
            </div>
          </ShowcaseAction>
        </ShowcaseActions>
      }
      controls={
        <ShowcaseControlGroup
          description="Double-click a tab to hide or show the panel."
          title="Keyboard"
        >
          <ShowcaseKeys keys={KEYS} />
        </ShowcaseControlGroup>
      }
      demo={
        <>
          <div
            class="sw-spreadsheet-window"
            data-testid="spreadsheet-window"
            style={frame_width() === null ? undefined : { "max-width": `${frame_width()}px` }}
          >
            <div
              class="sw-showcase__grid"
              ref={(element) => {
                host = element;
              }}
            />
          </div>
          <ActionError error={error()} />
        </>
      }
      demoLabel="Live spreadsheet"
      demoTitle="Northwind / 2026 sales.xlsx"
    />
  );
}
