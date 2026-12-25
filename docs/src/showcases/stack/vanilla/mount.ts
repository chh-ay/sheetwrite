import "@sheetwrite/core/styles.css";
import { siteColorScheme } from "../../site-grid-theme.js";
import type { MountStackApp } from "../stack-apps.js";
import { showInvoice } from "./invoice.js";
import { styles } from "./order.js";

export const mount: MountStackApp = (host, theme) => {
  host.innerHTML = `<main><div class="sheetwrite-fill"></div></main><div class="desk"></div>`;
  const [sheet, desk] = [host.querySelector("main div"), host.querySelector(".desk")];
  if (!(sheet instanceof HTMLElement && desk instanceof HTMLElement)) {
    throw new Error("The page has no sheet");
  }
  const is_dark = () => siteColorScheme() === "dark";
  const isPhone = matchMedia("(max-width: 43.999rem)").matches;
  const look = (next: typeof theme) => ({
    ...next,
    rowHeight: 30,
    ...(isPhone && { rowHeaderWidth: 0 }),
  });
  const grid = showInvoice(sheet, desk, { theme: look(theme), isDark: is_dark(), isPhone });
  return {
    setTheme: (next) =>
      void grid.then((ready) => {
        ready.replaceTheme(look(next));
        ready.store.applyTransaction({ patches: styles(is_dark()) });
      }),
    unmount: () => void grid.then((ready) => ready.destroy()),
  };
};
