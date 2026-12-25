<script lang="ts">
  import type { Theme } from "@sheetwrite/core";
  import { type Grid, SheetwriteGrid } from "@sheetwrite/svelte";

  import { fitSheet } from "../fit-sheet.js";
  import { cell, colors, data, type Group, readMonth, SPENT, workbook } from "./budget.js";
  import { fields, GAP } from "./fields.js";

  interface Props {
    theme: Partial<Theme>;
    isDark: boolean;
    isPhone: boolean;
  }
  let { theme, isDark, isPhone }: Props = $props();

  const config = { toolbar: false, tabs: false, freezeBars: false };
  let grid = $state<Grid>();
  let month = $state.raw<Group[]>([]);
  let picked = $state<number>();
  let [width, height] = $state([0, 0]);
  let map = $state<HTMLElement>();

  // A field for each thing, as large as what was spent on it. The last ones need no gap beside them.
  const shown = $derived(
    map ? fields(month, width + GAP, height + GAP, getComputedStyle(map).fontFamily) : [],
  );

  $effect(() => {
    if (!grid) return;
    fitSheet(grid);
    month = readMonth(grid);
  });

  $effect(() => {
    grid?.store.applyTransaction({ patches: colors(isDark) });
  });

  // A press selects the amount in the sheet, so one can type at once.
  function pick(row: number) {
    grid?.setSelection({ kind: "cell", addr: cell(row, SPENT) });
    grid?.scrollToCell(cell(row, SPENT));
    document.querySelector<HTMLElement>("main .sheetwrite")?.focus({ preventScroll: true });
  }

  function follow() {
    const selection = grid?.getSelection();
    picked = selection?.kind === "cell" ? selection.addr.row : undefined;
  }
</script>

<div class="month" bind:this={map} bind:clientWidth={width} bind:clientHeight={height}>
  {#each shown as { item, group, text, x, y, width, height } (item.row)}
    <button
      type="button"
      title="{item.name}: ${item.spent} of ${item.planned}"
      aria-label="{item.name}: ${item.spent} of ${item.planned}"
      data-picked={item.row === picked || undefined}
      data-layout={text?.layout}
      style:left="{x}px"
      style:top="{y}px"
      style:width="{width}px"
      style:height="{height}px"
      style:padding="{text?.padding ?? 0}px"
      style:color={group.ink}
      style:--color={group.color}
      onclick={() => pick(item.row)}
    >
      {#if text}
        <span style:font-size="{text.nameSize}px">{text.name}</span>
        {#if text.amount}<strong style:font-size="{text.amountSize}px">{text.amount}</strong>{/if}
        {#if text.mark}<em>{text.mark}</em>{/if}
      {/if}
    </button>
  {/each}
</div>

<main>
  <SheetwriteGrid
    bind:grid
    workbook={workbook(isPhone)}
    {data}
    theme={{ ...theme, rowHeight: 28, headerHeight: 30, ...(isPhone && { rowHeaderWidth: 0 }) }}
    presentation="data-grid"
    {config}
    fill
    onGridChange={() => (month = grid ? readMonth(grid) : [])}
    onSelectionChange={follow}
  />
</main>
