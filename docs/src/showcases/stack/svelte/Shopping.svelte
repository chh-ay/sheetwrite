<script lang="ts">
  import type { Theme } from "@sheetwrite/core";
  import { type Grid, Sheetwrite } from "@sheetwrite/svelte";

  import { fitSheet } from "../fit-sheet.js";
  import { budget, columns, items } from "./shopping.js";

  let { theme }: { theme: Partial<Theme> } = $props();

  const PRICE = 2;
  /** The width of the check boxes beside the row numbers. */
  const CHECK_BOXES = 28;
  const config = { toolbar: false, tabs: false, freezeBars: false };
  let grid = $state<Grid | undefined>();
  let left = $state(budget);

  // What is ticked is bought.
  function count() {
    if (!grid) return;
    const { store } = grid;
    const sheet = grid.getActiveSheet();
    const prices = grid
      .getSelectedRows()
      .map((row) => Number(store.getCell({ sheet, row, col: PRICE }).resolved));
    left = budget - prices.reduce((sum, price) => sum + price, 0);
  }

  $effect(() => {
    if (grid) fitSheet(grid, CHECK_BOXES);
  });
</script>

<header>
  Left of ${budget} <strong>${left.toFixed(2)}</strong>
</header>
<main>
  <Sheetwrite
    bind:grid
    {columns}
    defaultRows={items}
    {theme}
    {config}
    fill
    rowSelection
    onRowSelectionChange={count}
    onGridChange={count}
  />
</main>
