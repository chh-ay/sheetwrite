import type { LiveGridSource } from "@docs/figures/live-workbooks.js";
import type { SheetCells } from "@docs/lib/sheet-fence.js";
import {
  createEffect,
  createMemo,
  createSignal,
  For,
  mergeProps,
  on,
  onCleanup,
  Show,
} from "solid-js";

import { CaptionText } from "./CaptionText.js";

interface LiveGridProps {
  /** A workbook of figures/live-workbooks.ts, for a grid that a table can't say: a chart, a pivot. */
  readonly name?: string;
  /** The cells of a `sheet` fence as JSON, and the sheet's rows (lib/sheet-fence.ts). */
  readonly cells?: string;
  readonly rows?: number | string;
  /** The grid's height in CSS pixels; the space is held before the grid loads. */
  readonly height?: number | string;
  /** The grid region's accessible name. */
  readonly label: string;
  /** Text between backticks is inline code. */
  readonly caption?: string;
}

/** Load the grid this far before it scrolls into view. */
const PRELOAD_MARGIN = "200px";
const DEFAULT_HEIGHT = 240;
const CODE_OF_A = 65;

/** Numbers and formulas stand at the right, as in the grid. */
const is_numeric = (cell: string): boolean =>
  cell !== "" && (cell.startsWith("=") || !Number.isNaN(Number(cell)));

/** The sheet as a table, with the letters and numbers that a sheet has. */
function SheetTable(props: Readonly<{ cells: SheetCells; label: string }>) {
  return (
    <table aria-label={props.label} class="sw-live-grid__table">
      <thead>
        <tr>
          <th aria-label="Row" scope="col" />
          <For each={props.cells[0]}>
            {(_, column) => <th scope="col">{String.fromCharCode(CODE_OF_A + column())}</th>}
          </For>
        </tr>
      </thead>
      <tbody>
        <For each={props.cells}>
          {(row, index) => (
            <tr>
              <th scope="row">{index() + 1}</th>
              <For each={row}>
                {(cell) => <td data-numeric={is_numeric(cell) ? "" : undefined}>{cell}</td>}
              </For>
            </tr>
          )}
        </For>
      </tbody>
    </table>
  );
}

/** "idle" until the grid scrolls near, then "loading", then "ready" or "failed". */
type LiveGridState = "idle" | "loading" | "ready" | "failed";

/**
 * An editable grid on a docs page. The page holds its space from the start,
 * so nothing moves when it loads, and the engine, the styles and the
 * workbook load only when the grid comes near the viewport.
 */
export function LiveGrid(rawProps: LiveGridProps) {
  const props = mergeProps({ height: DEFAULT_HEIGHT }, rawProps);
  let host!: HTMLDivElement;
  const [state, set_state] = createSignal<LiveGridState>("idle");

  const cells = createMemo((): SheetCells => JSON.parse(props.cells ?? "[]"));
  const source = (): LiveGridSource =>
    props.name === undefined ? { cells: cells(), rows: Number(props.rows) } : { name: props.name };

  createEffect(
    on(source, (shown) => {
      const element = host;
      let dispose: (() => void) | undefined;
      const removal = new AbortController();
      const observer = new IntersectionObserver(
        (entries) => {
          if (!entries.some((entry) => entry.isIntersecting)) return;
          observer.disconnect();
          set_state("loading");
          Promise.all([
            import("@docs/figures/live-grid.js"),
            import("@docs/figures/live-workbooks.js"),
          ])
            .then(([{ mountLiveGrid: mount_live_grid }, { liveWorkbook: live_workbook }]) =>
              mount_live_grid(element, live_workbook(shown), removal.signal),
            )
            .then(
              (teardown) => {
                if (removal.signal.aborted) return teardown();
                dispose = teardown;
                set_state("ready");
              },
              () => {
                if (!removal.signal.aborted) set_state("failed");
              },
            );
        },
        { rootMargin: PRELOAD_MARGIN },
      );
      observer.observe(element);
      onCleanup(() => {
        removal.abort();
        observer.disconnect();
        dispose?.();
      });
    }),
  );

  return (
    <figure class="sw-live-grid" data-state={state()}>
      <p aria-hidden="true" class="sw-live-grid__bar">
        <span class="sw-live-grid__live">Live</span>
        <span class="sw-live-grid__name">{props.label}</span>
      </p>
      <div
        aria-busy={state() === "loading"}
        aria-label={props.label}
        class="sw-live-grid__host"
        ref={(element) => {
          host = element;
        }}
        role="region"
        style={{ height: `${props.height}px` }}
      >
        {/* The page's own table: there from the start, and for good without script. */}
        <Show when={state() !== "ready" && cells().length > 0}>
          <SheetTable cells={cells()} label={props.label} />
        </Show>
        <Show when={state() === "failed"}>
          <p class="sw-live-grid__status">The live grid could not load. Reload to try again.</p>
        </Show>
      </div>
      <Show when={props.caption}>
        {(caption) => (
          <figcaption>
            <CaptionText text={caption()} />
          </figcaption>
        )}
      </Show>
    </figure>
  );
}
