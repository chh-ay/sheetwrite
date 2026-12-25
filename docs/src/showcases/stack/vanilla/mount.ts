import "@sheetwrite/core/styles.css";
import type { MountStackApp } from "../stack-apps.js";
import { showInvoice } from "./invoice.js";

export const mount: MountStackApp = (host, theme) => {
  host.innerHTML = `<header>To pay <strong></strong></header><main><div class="sheetwrite" style="height: 100%"></div></main>`;
  const [sheet, sum] = [host.querySelector("main div"), host.querySelector("strong")];
  if (!(sheet instanceof HTMLElement) || sum === null) throw new Error("The page has no sheet");
  const grid = showInvoice(sheet, sum, theme);
  return {
    setTheme: (next) => void grid.then((ready) => ready.replaceTheme(next)),
    unmount: () => void grid.then((ready) => ready.destroy()),
  };
};
