import { errorText } from "@docs/lib/errors.js";
import { createGrid, type Grid, initSheetwrite, type Workbook } from "@sheetwrite/core";
import { createSignal, onCleanup, onMount } from "solid-js";

import "@sheetwrite/core/styles.css";

const DISTRIBUTION_GRID_STYLE = { width: "600px", height: "300px" } as const;
/** A formula shows this while the engine family of its function loads. */
const LOADING_VALUE = "#GETTING_DATA";

const workbook: Workbook = {
  activeSheet: "distribution",
  sheets: [
    {
      id: "distribution",
      name: "Distribution",
      rowCount: 2,
      columns: [{ key: "probability", header: "Probability", width: 240, type: "number" }],
    },
  ],
};

/**
 * A grid with one NORM.S.DIST formula. The function is in the engine's stats
 * family, so the cell shows `#GETTING_DATA` first; the fixture reports the value
 * once the family arrives and the formula calculates again.
 */
export function FormulasEngineFixture() {
  let host: HTMLElement | undefined;
  const [status, set_status] = createSignal("loading");
  const [value, set_value] = createSignal("");

  onMount(() => {
    const element = host;
    if (!element) return;
    let is_disposed = false;
    let grid: Grid | undefined;
    let stop_changes: (() => void) | undefined;
    onCleanup(() => {
      is_disposed = true;
      stop_changes?.();
      grid?.destroy();
    });

    void initSheetwrite().then(
      () => {
        if (is_disposed) return;
        const mounted = createGrid(element, { workbook });
        grid = mounted;
        const address = { sheet: "distribution", row: 0, col: 0 };
        const report_value = () => {
          const resolved = String(mounted.store.getCell(address).resolved);
          set_value(resolved);
          if (resolved !== LOADING_VALUE) set_status("ready");
        };
        stop_changes = mounted.on("change", report_value);
        const result = mounted.applyTransaction({
          patches: [
            {
              op: "set",
              addr: address,
              value: { kind: "formula", src: "=NORM.S.DIST(1,TRUE)" },
            },
          ],
        });
        if (result.status !== "applied") throw new Error("Formula fixture edit was not applied.");
        report_value();
      },
      (error: unknown) => {
        if (!is_disposed) set_status(errorText(error));
      },
    );
  });

  return (
    <>
      <output id="formula-engine-status" data-status={status()}>
        {status()}
      </output>
      <output id="formula-engine-value">{value()}</output>
      <section
        ref={(element) => {
          host = element;
        }}
        aria-label="Distribution grid"
        style={DISTRIBUTION_GRID_STYLE}
      />
    </>
  );
}
