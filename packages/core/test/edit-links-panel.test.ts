import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { type ExternalLinkResolver, externalLinksAddon } from "../src/external-links.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { ExternalLink, Grid, Workbook } from "../src/types.js";
import { eventually } from "./fixtures.js";

let restore: () => void;
const grids: Grid[] = [];

// The ribbon and the panel load as their own chunks in a grid, so the tests
// load them the same way.
const RIBBON_MODULE = "../src/ribbon/ribbon.js";
const PANEL_MODULE = "../src/panels/edit-links-panel.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [externalLinksAddon()] });
  await import(RIBBON_MODULE);
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

const budget: ExternalLink = {
  book: "Budget.xlsx",
  target: "https://files.example/Budget.xlsx",
  sheets: [{ name: "Annual", cells: [{ row: 0, col: 0, value: 7 }] }],
};
const A1 = { sheet: "s1", row: 0, col: 0 };

async function setup(external_links?: ExternalLink[], resolve?: ExternalLinkResolver) {
  const workbook: Workbook = {
    ...(external_links === undefined ? {} : { externalLinks: external_links }),
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet1",
        rowCount: 10,
        columns: ["a", "b"].map((key) => ({
          key,
          header: key.toUpperCase(),
          width: 100,
        })),
      },
    ],
  };
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 1400 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);
  const grid = buildGrid(host, {
    workbook,
    readOnly: false,
    config: { ribbon: true },
    addons: { externalLinks: { resolve } },
  });
  grids.push(grid);
  await import(RIBBON_MODULE);
  grid.applyTransaction({
    patches: [{ op: "set", addr: A1, value: { kind: "formula", src: "=[Budget.xlsx]Annual!A1" } }],
  });

  const command_button = (id: string): HTMLButtonElement | null => {
    const button = host.querySelector<HTMLButtonElement>(
      `.sheetwrite-ribbon [data-command="${id}"]`,
    );
    for (let node: HTMLElement | null = button; node !== null; node = node.parentElement) {
      if (node.hidden) return null;
    }
    return button;
  };
  const open_tab = (name: string): void => {
    const tab = [...host.querySelectorAll<HTMLElement>('[role="tab"]')].find(
      (candidate) => candidate.textContent === name,
    );
    if (tab === undefined) throw new Error(`no ribbon tab "${name}"`);
    tab.click();
  };
  const open_panel = async (): Promise<void> => {
    open_tab("Data");
    const command = command_button("editLinks");
    if (command === null) throw new Error("Edit Links is not shown");
    command.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));

    await loadPanels(grid);
    await import(PANEL_MODULE);
    await eventually(
      () => host.querySelector(".sheetwrite-panel-skeleton") === null,
      "the Edit Links panel loads",
    );
  };
  const control = <T extends HTMLElement>(key: string): T => {
    const element = host.querySelector<T>(`.sheetwrite-panel [data-focus-key="${key}"]`);
    if (element === null) throw new Error(`no panel control ${key}`);
    return element;
  };
  const panel_text = (): string => host.querySelector(".sheetwrite-panel")?.textContent ?? "";
  return {
    grid,
    commandButton: command_button,
    openTab: open_tab,
    openPanel: open_panel,
    control,
    panelText: panel_text,
  };
}

it("lists the links and updates their values through the grid's resolver", async () => {
  const without_resolver = await setup([budget]);
  await without_resolver.openPanel();
  expect(without_resolver.panelText()).toContain("Budget.xlsx");
  expect(without_resolver.panelText()).toContain("Location: https://files.example/Budget.xlsx");
  expect(without_resolver.panelText()).toContain("Status: Saved values");
  expect(without_resolver.control<HTMLButtonElement>("update-all").disabled).toBe(true);

  const requests: string[] = [];
  const {
    grid,
    openPanel: open_panel,
    control,
    panelText: panel_text,
  } = await setup([budget], async ({ book }) => {
    requests.push(book);
    return [{ name: "Annual", cells: [{ row: 0, col: 0, value: 9 }] }];
  });
  await open_panel();
  const saved = Promise.withResolvers<void>();
  const stop = grid.on("change", () => saved.resolve());
  control<HTMLButtonElement>("update-budget.xlsx").click();
  await saved.promise;
  stop();
  // The panel records each status after the update's transaction commits.
  await Promise.resolve();

  expect(requests).toEqual(["Budget.xlsx"]);
  expect(grid.store.getCell(A1).resolved).toBe(9);
  expect(panel_text()).toContain("Status: Updated");
});

it("changes the source and breaks the link from the panel", async () => {
  const { grid, openPanel: open_panel, control } = await setup([budget]);
  await open_panel();

  control<HTMLButtonElement>("source-budget.xlsx").click();
  control<HTMLInputElement>("source-book-budget.xlsx").value = "Plan.xlsx";
  control<HTMLInputElement>("source-target-budget.xlsx").value = "Plan.xlsx";
  control<HTMLButtonElement>("source-save-budget.xlsx").click();
  expect(grid.store.getFormula(A1)).toBe("=[Plan.xlsx]Annual!A1");
  expect(grid.store.getCell(A1).resolved).toBe(7);

  control<HTMLButtonElement>("break-plan.xlsx").click();
  control<HTMLButtonElement>("break-confirm-plan.xlsx").click();
  expect(grid.store.getFormula(A1)).toBeNull();
  expect(grid.store.getCell(A1).resolved).toBe(7);
  expect(grid.store.getWorkbook().externalLinks).toBeUndefined();

  grid.undo();
  expect(grid.store.getFormula(A1)).toBe("=[Plan.xlsx]Annual!A1");
});
