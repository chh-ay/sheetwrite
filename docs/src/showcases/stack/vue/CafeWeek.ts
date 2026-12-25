import type { Grid } from "@sheetwrite/core";
import { type GridReadyEvent, SheetwriteGrid } from "@sheetwrite/vue";
import { defineComponent, h, ref, shallowRef, watch } from "vue";

import { fitSheet } from "../fit-sheet.js";
import { cafe, colors, FIRST, type Role, TOP, week } from "./cafe.js";
import { type Day, readDay, whoFills } from "./day.js";
import { DayPicture } from "./DayPicture.js";

const config = { toolbar: false, freezeBars: false };

export const CafeWeek = defineComponent({
  props: { theme: Object, isDark: Boolean, isSmall: Boolean },
  setup(props) {
    const grid = shallowRef<Grid>();
    const day = shallowRef<Day>();
    const lit = ref<number>();
    const workbook = cafe(props.isSmall);

    // The picture shows what the sheet says, after each change.
    function start(event: GridReadyEvent) {
      grid.value = event.grid;
      event.grid.store.applyTransaction({ patches: [...week(), ...colors(props.isDark)] });
      event.grid.store.on("change", read);
      fitSheet(event.grid);
    }

    function read() {
      day.value = grid.value && readDay(grid.value);
    }

    // One press fills the whole gap, and is one step to undo.
    function fill(role: Role, slot: number) {
      const shift = day.value && whoFills(day.value, role, slot);
      if (!day.value || !shift) return;
      const { person, from, to } = shift;
      const row = TOP + person;
      const colCount = to - from + 1;
      const range = {
        sheet: day.value.name,
        start: { row, col: FIRST + from },
        end: { row, col: FIRST + to },
      };
      const block = { rowCount: 1, colCount, values: Array<number>(colCount).fill(1) };
      grid.value?.applyTransaction({ patches: [{ op: "setBlock", range, block }] });
      select(person, slot);
      lit.value = person;
    }

    function select(person: number, slot: number) {
      const addr = { sheet: day.value?.name ?? "", row: TOP + person, col: FIRST + slot };
      grid.value?.setSelection({ kind: "cell", addr });
      grid.value?.scrollToCell(addr);
      document.querySelector<HTMLElement>("main .sheetwrite")?.focus({ preventScroll: true });
    }

    // A person's squares and their name in the sheet light up together.
    function point(event: PointerEvent) {
      const isCell = (event.target as Element).closest(".sheetwrite-viewport") !== null;
      const cell = isCell ? grid.value?.getCellAtPoint(event.clientX, event.clientY) : null;
      lit.value = cell && cell.row >= TOP ? cell.row - TOP : undefined;
    }

    watch([lit, day], ([person, today]) => {
      if (person === undefined || !today) return grid.value?.highlightCells(null);
      const name = { row: TOP + person, col: 0 };
      const range = { sheet: today.name, start: name, end: name };
      grid.value?.highlightCells([range], props.isDark ? "#ffffff2e" : "#ffd23f61");
    });

    watch(
      () => props.isDark,
      (isDark) => grid.value?.store.applyTransaction({ patches: colors(isDark) }),
    );

    return () => [
      day.value
        ? h(DayPicture, {
            day: day.value,
            lit: lit.value,
            onFill: fill,
            onSelect: select,
            onLight: (person) => {
              lit.value = person;
            },
          })
        : h("div", { class: "cafe" }),
      h("main", { onPointermove: point, onPointerleave: () => (lit.value = undefined) }, [
        h(SheetwriteGrid, {
          workbook,
          theme: {
            ...props.theme,
            rowHeight: 30,
            ...(props.isSmall ? bare : { headerHeight: 30 }),
          },
          presentation: "data-grid",
          config,
          fill: true,
          onReady: start,
          onActiveSheetChange: read,
        }),
      ]),
    ];
  },
});

/** A small screen has the hours under the picture, and no room for row numbers. */
const bare = { headerHeight: 0, rowHeaderWidth: 0 };
