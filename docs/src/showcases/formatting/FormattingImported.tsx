import { createEffect, For, on, onCleanup, Show } from "solid-js";

import { ShowcaseSection } from "../layout/ShowcaseLayout.js";
import { roundTripReport } from "./store.js";

/** The workbook the XLSX proof re-imported, once the reader has run it. */
export function FormattingImported() {
  return (
    <Show when={roundTripReport()}>
      {(report) => {
        let host!: HTMLDivElement;
        createEffect(
          on(report, (current) => {
            let dispose: (() => void) | undefined;
            const removal = new AbortController();
            import("./boot.js")
              .then(({ showImportedBudget: show_imported_budget }) =>
                show_imported_budget(host, current.snapshot, removal.signal),
              )
              .then(
                (teardown) => {
                  dispose = teardown;
                },
                (error: unknown) => {
                  if (!removal.signal.aborted) throw error;
                },
              );
            onCleanup(() => {
              removal.abort();
              dispose?.();
            });
          }),
        );
        return (
          <ShowcaseSection id="formatting-imported" title="The re-imported workbook">
            <div
              aria-label="Re-imported operating budget"
              class="sw-formatting-imported"
              ref={(element) => {
                host = element;
              }}
            />
            <Show when={report().differences.length > 0}>
              <p>{report().differences.join(", ")}</p>
            </Show>
            <For each={report().warnings}>{(warning) => <p>{warning.message}</p>}</For>
          </ShowcaseSection>
        );
      }}
    </Show>
  );
}
