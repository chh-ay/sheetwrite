import { it } from "bun:test";
import assert from "node:assert/strict";

import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite, PIVOT_GROUP_FIELD_BASE } from "../src/index.js";
import type { DocumentOp, PivotDefinition } from "../src/index.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { pivotsAddon } from "../src/pivots.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { elementAdded, installCoreStyles } from "./fixtures.js";

it("inserts a pivot and edits its field list with one setPivot per action", async () => {
  await initSheetwrite({ addons: [pivotsAddon()] });
  const restore = installCanvasTestStubs();
  const remove_styles = installCoreStyles();
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 900 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);

  const columns = Array.from({ length: 10 }, (_, index) => ({
    key: `c${index}`,
    header: `C${index}`,
    width: 80,
  }));
  const grid = buildGrid(host, {
    workbook: {
      activeSheet: "data",
      sheets: [{ id: "data", name: "Data", rowCount: 30, columns }],
    },
    config: { ribbon: true },
  });
  // The ribbon mounts when its lazy chunk arrives. Awaiting the same import does
  // not order this probe after the grid's own `import().then`, so wait for the
  // mounted ribbon itself; the first submit loads the panel controller.
  await elementAdded(host, ".sheetwrite-ribbon", HTMLDivElement);

  const ops: PivotDefinition[] = [];
  const set_pivot = grid.setPivot.bind(grid);
  grid.setPivot = (pivot, sheet) => {
    ops.push(structuredClone(pivot));
    return set_pivot(pivot, sheet);
  };

  const press = (target: Element) =>
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  const find = <T extends Element = HTMLElement>(selector: string): T => {
    const element = host.querySelector<T>(selector);
    if (element === null) throw new Error(`nothing matches ${selector}`);
    return element;
  };
  const by_label = <T extends Element = HTMLButtonElement>(label: string): T =>
    find<T>(`[aria-label="${label}"]`);
  /** Open a field's menu from the keyboard and run the entry named `entry`. */
  const run_menu = (button: string, entry: string): void => {
    press(by_label(button));
    const item = [
      ...host.querySelectorAll<HTMLElement>('.sheetwrite-panel-menu [role="menuitem"]'),
    ].find((candidate) => candidate.textContent === entry);
    if (item === undefined) throw new Error(`no "${entry}" in ${button}`);
    press(item);
  };
  const last_op = (): PivotDefinition => {
    const op = ops.at(-1);
    if (op === undefined) throw new Error("no setPivot ran");
    return op;
  };

  try {
    // Date holds serials in a date format, in January and February; Shipped
    // holds serials in a date column, all in January.
    const data = [
      ["Region", "Month", "Amount", "Date", "Shipped"],
      ["East", "Jan", 10, 45662, 45663],
      ["West", "Jan", 20, 45663, 45664],
      ["East", "Feb", 5, 45694, 45665],
    ];
    const patches = data.flatMap((row, r) =>
      row.map((value, col): DocumentOp => ({
        op: "set",
        addr: { sheet: "data", row: r, col },
        value: { kind: "literal", value },
      })),
    );
    patches.push(
      {
        op: "setRangeStyle",
        range: { sheet: "data", start: { row: 1, col: 3 }, end: { row: 3, col: 3 } },
        style: { numberFormat: { code: "m/d/yyyy" } },
      },
      { op: "setColumn", sheet: "data", col: 4, patch: { numberFormat: "m/d/yyyy" } },
    );
    assert.equal(grid.applyTransaction({ patches }).status, "applied");
    const source = { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 4 } };
    grid.setSelection({ kind: "range", range: source });

    // Insert › PivotTable at a typed cell.
    const insert_tab = [...host.querySelectorAll<HTMLElement>('[role="tab"]')].find(
      (tab) => tab.textContent === "Insert",
    );
    if (insert_tab === undefined) throw new Error("the ribbon has no Insert tab");
    insert_tab.click();
    // Let the tab's fit frame settle before opening its popup, just as a user
    // clicks after the tab has painted. A fit pass closes floating surfaces.
    const fitted = Promise.withResolvers<void>();
    requestAnimationFrame(() => fitted.resolve());
    await fitted.promise;
    const button = find<HTMLButtonElement>(
      '.sheetwrite-ribbon-panel:not([hidden]) [aria-label="PivotTable"]',
    );
    assert.equal(button.disabled, false, "the engine's store enables Insert › PivotTable");
    press(button);
    const form = find<HTMLFormElement>("form.sheetwrite-ribbon-popup");
    // The dialog lists the data choices first, as Excel's does, so fields are found by their labels.
    const labelled = (text: string): HTMLInputElement | undefined =>
      [...form.querySelectorAll("label")]
        .find((label) => label.textContent?.trim().startsWith(text))
        ?.querySelector("input") ?? undefined;
    const existing = labelled("Existing worksheet");
    const location = labelled("Location");
    assert.ok(location);
    assert.ok(existing);
    existing.checked = true;
    existing.dispatchEvent(new Event("change", { bubbles: true }));
    location.value = "Nowhere!A1";
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    await loadPanels(grid);
    await Promise.resolve();
    assert.equal(ops.length, 0, "a bad location makes no pivot");
    assert.equal(find(".sheetwrite-ribbon-form-error").textContent, "No sheet has this name.");

    location.value = "E2:F3";
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    await loadPanels(grid);
    await Promise.resolve();
    assert.equal(ops.length, 0, "a destination range must not silently become its first cell");
    assert.equal(
      find(".sheetwrite-ribbon-form-error").textContent,
      "Enter a cell for the pivot table, for example Sheet1!H2.",
    );

    location.value = "H2";
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    await loadPanels(grid);
    await Promise.resolve();
    assert.deepEqual(last_op(), {
      id: "pivot-1",
      name: "PivotTable1",
      source: { range: source },
      anchor: { row: 1, col: 7 },
      rows: [],
      columns: [],
      values: [],
    });
    assert.equal(find(".sheetwrite-panel-title").textContent, "PivotTable Fields");

    // Ticking a field puts it where Excel does: text and dates in Rows,
    // numbers in Values as a Sum. Unticking takes it out of every area.
    const tick = (name: string, checked: boolean): void => {
      const box = [...host.querySelectorAll<HTMLInputElement>('[aria-label="Fields"] input')].find(
        (candidate) => candidate.closest("label")?.textContent === name,
      );
      if (box === undefined) throw new Error(`no ${name} checkbox in the field list`);
      box.checked = checked;
      box.dispatchEvent(new Event("change", { bubbles: true }));
    };
    tick("Region", true);
    assert.deepEqual(last_op().rows, [0]);
    tick("Amount", true);
    assert.deepEqual(last_op().values, [{ field: 2, aggregation: "SUM" }]);
    tick("Date", true);
    // Verified in Excel 16.0.20625: dates in two months of one year group by
    // Months and Days above the date field, each with its items collapsed.
    assert.deepEqual(
      [last_op().rows, last_op().groups, last_op().collapsed],
      [
        [0, PIVOT_GROUP_FIELD_BASE, PIVOT_GROUP_FIELD_BASE + 1, 3],
        [
          { field: 3, dates: { by: "months" } },
          { field: 3, dates: { by: "days" } },
        ],
        [
          { field: PIVOT_GROUP_FIELD_BASE, all: true },
          { field: PIVOT_GROUP_FIELD_BASE + 1, all: true },
        ],
      ],
      "a date field goes to Rows with Excel's automatic grouping",
    );
    const months = PIVOT_GROUP_FIELD_BASE;
    const days = PIVOT_GROUP_FIELD_BASE + 1;
    tick("Days (Date)", false);
    assert.deepEqual(last_op().rows, [0, months, 3]);
    tick("Days (Date)", true);
    assert.deepEqual(last_op().rows, [0, months, 3, days]);
    run_menu("Months (Date) field actions", "Add to Report Filter");
    const kept_months = last_op().filters?.find((filter) => filter.field === months)?.values;
    assert.ok(
      kept_months?.includes(1) && kept_months.includes(12),
      "a date level filter keeps every month",
    );
    tick("Months (Date)", false);
    assert.deepEqual([last_op().rows, last_op().filters], [[0, 3, days], []]);
    tick("Days (Date)", false);
    tick("Shipped", true);
    assert.deepEqual(
      [last_op().rows, last_op().values.length],
      [[0, 3, 4], 1],
      "a date field goes to Rows, by its format or its column's type; dates in one month stay daily",
    );
    run_menu("Region field actions", "Add to Report Filter");
    tick("Region", false);
    assert.deepEqual([last_op().rows, last_op().filters], [[3, 4], []]);
    for (const name of ["Amount", "Date", "Shipped"]) tick(name, false);
    assert.deepEqual([last_op().rows, last_op().values], [[], []]);

    // Search hides the fields whose names do not contain it.
    const search = by_label<HTMLInputElement>("Search fields");
    const shown_fields = (): string[] =>
      [...host.querySelectorAll<HTMLElement>('[aria-label="Fields"] li')]
        .filter((item) => !item.hidden)
        .map((item) => item.querySelector("label")?.textContent ?? "");
    search.value = "on";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    assert.deepEqual(shown_fields(), ["Region", "Month", "Months (Date)"]);
    search.value = "";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    assert.deepEqual(shown_fields(), [
      "Region",
      "Month",
      "Amount",
      "Date",
      "Shipped",
      "Months (Date)",
      "Days (Date)",
    ]);

    // Each menu action sets the expected definition.
    const actions_before_menus = ops.length;
    run_menu("Region field actions", "Add to Row Labels");
    assert.deepEqual(last_op().rows, [0]);

    run_menu("Amount field actions", "Add to Values");
    assert.deepEqual(last_op().values, [{ field: 2, aggregation: "SUM" }]);

    run_menu("Month field actions", "Add to Row Labels");
    assert.deepEqual(last_op().rows, [0, 1]);
    run_menu("Month in Rows actions", "Move Up");
    assert.deepEqual(last_op().rows, [1, 0]);
    run_menu("Region in Rows actions", "Move to Beginning");
    assert.deepEqual(last_op().rows, [0, 1]);

    run_menu("Month in Rows actions", "Move to Column Labels");
    assert.deepEqual([last_op().rows, last_op().columns], [[0], [1]]);

    // Settings forms commit once, on OK.
    const submit_settings = (): void => {
      find<HTMLFormElement>("form.sheetwrite-pivot-settings").dispatchEvent(
        new Event("submit", { cancelable: true }),
      );
    };
    // A value field's settings are Excel's Value Field Settings dialog, which the grid loads.
    run_menu("Sum of Amount in Values actions", "Value Field Settings…");
    const value_settings = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    const average = [...value_settings.querySelectorAll<HTMLElement>('[role="option"]')].find(
      (option) => option.dataset.value === "AVERAGE",
    );
    const ok = [...value_settings.querySelectorAll("button")].find(
      (candidate) => candidate.textContent === "OK",
    );
    assert.ok(average && ok);
    press(average);
    press(ok);
    const committed = Promise.withResolvers<void>();
    setTimeout(committed.resolve, 0);
    await committed.promise;
    assert.deepEqual(last_op().values, [{ field: 2, aggregation: "AVERAGE" }]);

    run_menu("Region in Rows actions", "Field Settings…");
    by_label<HTMLButtonElement>("Sort Region").value = "descending";
    submit_settings();
    assert.deepEqual(last_op().sort, [{ axis: "rows", field: 0, descending: true }]);

    run_menu("Region field actions", "Add to Report Filter");
    assert.deepEqual(last_op().filters, [{ field: 0, values: ["East", "West"] }]);
    run_menu("Region in Filters actions", "Field Settings…");
    const [, west] = host.querySelectorAll<HTMLInputElement>(".sheetwrite-pivot-settings input");
    assert.ok(west);
    west.checked = false;
    submit_settings();
    assert.deepEqual(last_op().filters, [{ field: 0, values: ["East"] }]);

    run_menu("Region in Filters actions", "Remove Field");
    assert.deepEqual([last_op().filters, last_op().rows], [[], [0]]);
    run_menu("Region in Rows actions", "Remove Field");
    assert.deepEqual(last_op().rows, []);

    // Drag and drop: a source field onto Rows, then out of its area.
    const drop = (target: Element) =>
      target.dispatchEvent(
        new MouseEvent("drop", { bubbles: true, cancelable: true, clientY: 1e6 }),
      );
    const region_item = by_label("Region field actions").closest("li");
    assert.ok(region_item);
    region_item.dispatchEvent(new Event("dragstart", { bubbles: true }));
    drop(find('.sheetwrite-panel-area[data-area="rows"]'));
    assert.deepEqual(last_op().rows, [0]);

    by_label("Region in Rows actions")
      .closest("li")
      ?.dispatchEvent(new Event("dragstart", { bubbles: true }));
    drop(find('[aria-label="Fields"]'));
    assert.deepEqual(last_op().rows, []);
    const menu_and_drag_actions = 14;
    assert.equal(
      ops.length - actions_before_menus,
      menu_and_drag_actions,
      "one setPivot per action",
    );

    // Undo from elsewhere updates the list in place.
    grid.undo();
    assert.ok(by_label("Region in Rows actions"), "undo puts Region back in Rows");

    // While the list is open, a commit rebuilds it only when what it shows
    // changed, and reads the source fields only when they can have changed.
    let field_reads = 0;
    const get_pivot_fields = grid.getPivotFields.bind(grid);
    grid.getPivotFields = (sheet: string, id: string) => {
      field_reads += 1;
      return get_pivot_fields(sheet, id);
    };
    const write = (
      sheet: string,
      row: number,
      col: number,
      value: string | number | { formula: string },
    ): void => {
      const patch: DocumentOp = {
        op: "set",
        addr: { sheet, row, col },
        value:
          typeof value === "object"
            ? { kind: "formula", src: value.formula }
            : { kind: "literal", value },
      };
      assert.equal(grid.applyTransaction({ patches: [patch] }).status, "applied");
    };
    /** Field reads of one write. */
    const reads_of = (run: () => void): number => {
      const before = field_reads;
      run();
      return field_reads - before;
    };
    const field_list = (): Element => find(".sheetwrite-panel-fields");
    const shown = field_list();
    write("data", 20, 9, "elsewhere");
    assert.equal(field_list(), shown, "a cell edit outside the source keeps the list");
    const widened = grid.applyTransaction({
      patches: [{ op: "setColumn", sheet: "data", col: 9, patch: { width: 120 } }],
    });
    assert.equal(widened.status, "applied");
    assert.equal(field_list(), shown, "a column width change keeps the list");

    const notes_added = grid.applyTransaction({
      patches: [
        {
          op: "addSheet",
          sheet: { id: "notes", name: "Notes", order: 1, rowCount: 5, columns, cells: [] },
        },
      ],
    });
    assert.equal(notes_added.status, "applied");
    assert.equal(field_list(), shown, "a new sheet keeps the list");
    assert.equal(
      reads_of(() => write("notes", 0, 0, 1)),
      0,
      "literal sources ignore other sheets",
    );
    assert.equal(
      reads_of(() => write("data", 21, 9, { formula: "=1+1" })),
      1,
    );
    assert.equal(
      reads_of(() => write("notes", 0, 0, 2)),
      1,
      "a formula on the source sheet counts",
    );
    const cleared = grid.applyTransaction({
      patches: [
        {
          op: "clearRange",
          range: { sheet: "data", start: { row: 21, col: 9 }, end: { row: 21, col: 9 } },
        },
      ],
    });
    assert.equal(cleared.status, "applied");
    assert.equal(
      reads_of(() => write("notes", 0, 0, 3)),
      0,
      "a cleared formula stops counting",
    );
    const removed = grid.applyTransaction({ patches: [{ op: "removeSheet", sheet: "notes" }] });
    assert.equal(removed.status, "applied");
    assert.equal(field_list(), shown, "other sheets' edits never rebuilt the list");

    write("data", 1, 2, "ten");
    assert.notEqual(
      field_list(),
      shown,
      "a source edit that changes a field type rebuilds the list",
    );
    const mixed = field_list();
    write("data", 1, 2, 10);
    assert.notEqual(field_list(), mixed, "a field's type returning rebuilds the list");
    write("data", 0, 0, "Area");
    assert.ok(by_label("Area field actions"), "a header edit renames the field");
    write("data", 0, 0, "Region");
    assert.ok(by_label("Region in Rows actions"), "the renamed field keeps its area");
    grid.getPivotFields = get_pivot_fields;

    // Selecting a cell of the output opens the field list.
    grid.openPanel(null);
    assert.equal(host.querySelector(".sheetwrite-panel"), null);
    grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 1, col: 7 } });
    assert.equal(find(".sheetwrite-panel-title").textContent, "PivotTable Fields");
    grid.setSelection({ kind: "cell", addr: { sheet: "data", row: 0, col: 0 } });
    assert.equal(host.querySelector(".sheetwrite-panel"), null, "leaving the output closes it");

    // Insert › PivotTable on a new sheet puts the pivot at A3 of that sheet.
    grid.setSelection({ kind: "range", range: source });
    await Promise.resolve();
    press(button);
    find<HTMLFormElement>("form.sheetwrite-ribbon-popup").dispatchEvent(
      new Event("submit", { cancelable: true }),
    );
    await loadPanels(grid);
    await Promise.resolve();
    // As in Excel, the new sheet goes to the left of the active one.
    const added = grid.store.getWorkbook().sheets[0];
    assert.equal(added?.name, "Sheet2");
    assert.equal(grid.getActiveSheet(), added?.id);
    const inserted = grid.getPivots(added?.id).find((pivot) => pivot.id === "pivot-2");
    assert.deepEqual(inserted?.anchor, { row: 2, col: 0 });
    assert.equal(find(".sheetwrite-panel-title").textContent, "PivotTable Fields");
    grid.undo();
    assert.deepEqual(
      grid.store.getWorkbook().sheets.map((sheet) => sheet.id),
      ["data"],
      "one undo removes the new sheet and its pivot",
    );
  } finally {
    grid.destroy();
    remove_styles();
    restore();
  }
});
