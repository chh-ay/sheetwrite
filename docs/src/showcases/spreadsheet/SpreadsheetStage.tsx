import { errorText } from "@docs/lib/errors.js";
import { observeSiteTheme } from "@docs/lib/site-theme.js";
import type { Grid } from "@sheetwrite/core";
import { createSignal, For, type JSX, onCleanup, onMount, Show } from "solid-js";

import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseKeys,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { whenNearViewport } from "../lib/near-viewport.js";
import type {
  SchemeColor,
  SpreadsheetScenario,
  SpreadsheetTotals,
} from "../scenarios/spreadsheet.js";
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

/** The ribbon's keyboard model, as the shell implements it, and the grid's dialogs. */
const KEYS = [
  { keys: ["Tab"], does: "Reach the ribbon tabs" },
  { keys: ["←", "→"], does: "Move between tabs" },
  { keys: ["Alt"], does: "Show KeyTips (⌥ on a Mac)" },
  { keys: ["Esc"], does: "Return to the grid" },
  { keys: ["Ctrl/⌘", "F"], does: "Find" },
  { keys: ["Ctrl/⌘", "H"], does: "Replace" },
  { keys: ["Ctrl/⌘", "1"], does: "Format Cells" },
] as const;

/** `Theme.accent` choices: the site's own, then three with a color for each scheme. */
const ACCENTS: readonly { id: string; label: string; color: SchemeColor | null }[] = [
  { id: "site", label: "Site", color: null },
  { id: "blue", label: "Blue", color: { light: "#0f6cbd", dark: "#62abf5" } },
  { id: "purple", label: "Purple", color: { light: "#7a3fc2", dark: "#c3a3f7" } },
  { id: "orange", label: "Orange", color: { light: "#b8470f", dark: "#f7a26b" } },
];

/** Density: `--sheetwrite-unit`, the step every space and corner is made of. */
const DENSITIES = [
  { id: "compact", label: "Compact", unit: "3px" },
  { id: "default", label: "Default", unit: "4px" },
  { id: "roomy", label: "Roomy", unit: "5px" },
] as const;

/** `--sheetwrite-radius-scale`: multiplies every corner, 0 square, 1 the default. */
const RADII = [
  { id: "square", label: "Square", scale: "0" },
  { id: "default", label: "Default", scale: "1" },
  { id: "round", label: "Round", scale: "2" },
] as const;

/**
 * A row of pressed-state buttons that picks one of `options`. `captioned`
 * shows `label` before the buttons, for a row no step names.
 */
function Choices<Option extends { readonly id: string; readonly label: string }>(props: {
  readonly label: string;
  readonly captioned?: boolean;
  readonly options: readonly Option[];
  readonly value: string;
  readonly disabled: boolean;
  readonly onPick: (option: Option) => void;
}): JSX.Element {
  return (
    <div aria-label={props.label} class="sw-spreadsheet-choices" role="group">
      <Show when={props.captioned}>
        <span aria-hidden="true" class="sw-spreadsheet-choices__caption">
          {props.label}
        </span>
      </Show>
      <For each={props.options}>
        {(option) => (
          <Button
            aria-pressed={props.value === option.id}
            data-size="sm"
            disabled={props.disabled}
            onClick={() => props.onPick(option)}
            variant="quiet"
          >
            {option.label}
          </Button>
        )}
      </For>
    </div>
  );
}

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
  const [accent_id, set_accent_id] = createSignal("site");
  const [accent, set_accent] = createSignal("");
  const [density, set_density] = createSignal<(typeof DENSITIES)[number]>(DENSITIES[1]);
  const [radius, set_radius] = createSignal<(typeof RADII)[number]>(RADII[1]);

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
            set_accent(created.accent());
            set_scenario(created);
          });
        })
        .catch((cause: unknown) => {
          if (!disposed) set_error(errorText(cause));
        });
    });
    // The site's light and dark switch changes the accent the grid paints with.
    const stop_theme = observeSiteTheme(() => {
      const created = scenario();
      if (created) set_accent(created.accent());
    });
    onCleanup(() => {
      disposed = true;
      stop_waiting();
      stop_theme();
      dispose?.();
    });
  });

  const ready = () => scenario() !== null;
  const last = () => props.salesLastRow;
  const frame_width = () => WIDTHS.find((option) => option.id === width())?.width ?? null;
  // Default sets no token, so each part keeps the inputs the stylesheets give it.
  const frame_style = (): JSX.CSSProperties => ({
    "max-width": frame_width() === null ? undefined : `${frame_width()}px`,
    "--sheetwrite-unit": density().id === "default" ? undefined : density().unit,
    "--sheetwrite-radius-scale": radius().id === "default" ? undefined : radius().scale,
  });
  const select_revenue = () => {
    scenario()?.selectRevenue();
    // AutoSum is the next click; the grid keeps focus for the keyboard too.
    host.querySelector<HTMLElement>(".sheetwrite")?.focus();
  };
  const pick_accent = (option: (typeof ACCENTS)[number]) => {
    const created = scenario();
    if (!created) return;
    created.setAccent(option.color);
    set_accent_id(option.id);
    set_accent(created.accent());
  };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={!ready()}
            hint={`then choose Home › AutoSum: the total appears in G${last() + 1}.`}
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
            hint={
              <>
                Select G2:G{last()}, type <code>Revenue</code> in the name box and press Enter. Then
                type <code>=SUM(Revenue)</code> in G{last() + 1}.
              </>
            }
            label="Name a range"
          />
          <ShowcaseAction
            hint={
              <>
                Select A1:A{last()}, Ctrl-drag (⌘-drag) over G1:G{last()}, then Insert › Chart ›
                Line. Date gives the categories and Revenue is one series. On a phone, type{" "}
                <code>
                  A1:A{last()},G1:G{last()}
                </code>{" "}
                in the name box.
              </>
            }
            label="Chart two columns"
          />
          <ShowcaseAction
            hint={`Select A2:A${last()}, press Ctrl+1 (⌘+1), then pick Number › Date and the type 2-Jan-26. Each date takes the d-mmm-yy format.`}
            label="Format the dates"
          />
          <ShowcaseAction
            hint="Right-click a cell, then Insert › Row Above. Undo removes it."
            label="Insert a row"
          />
          <ShowcaseAction
            hint={`Select A1:G${last()}, then Insert › Table (or Ctrl+L) and OK. Type Table1 in the name box to select its rows.`}
            label="Create a table"
          />
          <ShowcaseAction
            hint="Press Narrow in the window's bar: the ribbon folds its groups into dropdowns. Wide unfolds them."
            label="Narrow the window"
          />
        </ShowcaseActions>
      }
      controls={
        <>
          <ShowcaseControlGroup
            description="Double-click a tab to hide or show the panel."
            title="Keyboard"
          >
            <ShowcaseKeys keys={KEYS} />
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description="The accent sets the grid's Theme.accent and its selection colors; density and corners are CSS tokens on the host."
            title="Theme"
          >
            <div class="sw-spreadsheet-theme">
              <Choices
                captioned
                disabled={!ready()}
                label="Accent"
                onPick={pick_accent}
                options={ACCENTS}
                value={accent_id()}
              />
              <Choices
                captioned
                disabled={!ready()}
                label="Density"
                onPick={set_density}
                options={DENSITIES}
                value={density().id}
              />
              <Choices
                captioned
                disabled={!ready()}
                label="Corners"
                onPick={set_radius}
                options={RADII}
                value={radius().id}
              />
              <pre class="sw-spreadsheet-theme__code" data-testid="spreadsheet-theme-code">
                <code>
                  {`theme: { accent: "${accent()}", selectionBorder: "${accent()}" }\n--sheetwrite-unit: ${density().unit};\n--sheetwrite-radius-scale: ${radius().scale};`}
                </code>
              </pre>
            </div>
          </ShowcaseControlGroup>
        </>
      }
      demo={
        <>
          <div class="sw-spreadsheet-window" data-testid="spreadsheet-window" style={frame_style()}>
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
      demoActions={
        <Choices
          disabled={!ready()}
          label="Window width"
          onPick={(option) => set_width(option.id)}
          options={WIDTHS}
          value={width()}
        />
      }
      demoLabel="Live spreadsheet"
      demoTitle="Northwind / 2026 sales.xlsx"
      tryPlacement="below"
    />
  );
}
