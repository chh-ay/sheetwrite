import type { Grid } from "@sheetwrite/core";
import { type GridReadyEvent, Sheetwrite } from "@sheetwrite/vue";
import { defineComponent, h, ref } from "vue";

import { fitSheet } from "../fit-sheet.js";
import { columns, shifts } from "./week.js";

const HOURS = 4;
const config = { toolbar: false, tabs: false, freezeBars: false };

export const Shifts = defineComponent({
  props: { theme: Object },
  setup(props) {
    const hours = ref(0);
    let grid: Grid | undefined;

    // The hours of a shift are a formula: the end less the start.
    function start(event: GridReadyEvent) {
      grid = event.grid;
      const sheet = grid.getActiveSheet();
      const patches = shifts.map((_, row) => ({
        op: "set" as const,
        addr: { sheet, row, col: HOURS },
        value: { kind: "formula" as const, src: `=(D${row + 1}-C${row + 1})*24` },
      }));
      grid.store.applyTransaction({ patches });
      fitSheet(grid);
      addUp();
    }

    function addUp() {
      hours.value = grid?.aggregate(HOURS, "sum") ?? 0;
    }

    return () => [
      h("header", ["Hours this week ", h("strong", hours.value.toLocaleString("en-US"))]),
      h("main", [
        h(Sheetwrite, {
          columns,
          defaultRows: shifts,
          theme: props.theme,
          config,
          fill: true,
          onReady: start,
          onGridChange: addUp,
        }),
      ]),
    ];
  },
});
