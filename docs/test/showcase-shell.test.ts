import { afterEach, expect, it } from "bun:test";

import { pressRibbonCommand } from "../src/showcases/scenarios/showcase-shell.js";

afterEach(() => {
  document.body.replaceChildren();
});

// The ribbon arrives in its own chunk after the grid, so a scenario step that
// runs once the grid is ready (the queries showcase opens Queries &
// Connections at once) must wait for it instead of finding no Data tab.
it("presses a ribbon command once the lazily loaded ribbon replaces its placeholder", async () => {
  const shell = document.createElement("div");
  const placeholder = document.createElement("div");
  placeholder.className = "sheetwrite-chrome-placeholder";
  placeholder.dataset.chrome = "ribbon";
  shell.append(placeholder);
  document.body.append(shell);
  const pressed: string[] = [];

  const press = pressRibbonCommand(shell, "Data", "queries");
  const tab = document.createElement("button");
  tab.setAttribute("role", "tab");
  tab.textContent = "Data";
  tab.addEventListener("click", () => pressed.push("Data"));
  const command = document.createElement("button");
  command.dataset.command = "queries";
  command.addEventListener("click", () => pressed.push("queries"));
  placeholder.replaceWith(tab, command);
  await press;

  expect(pressed).toEqual(["Data", "queries"]);
});
