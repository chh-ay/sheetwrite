import "@sheetwrite/core/styles.css";
import { createGrid } from "@sheetwrite/core";

import { observeSiteTheme } from "../lib/site-theme.js";
import { siteGridTheme } from "../showcases/site-grid-theme.js";
import { LIVE_WORKBOOKS } from "./live-workbooks.js";

/**
 * Mount the live grid `name` in `host`, in the site's
 * theme, and follow theme changes. Resolves the teardown; rejects when
 * `signal` gives the start up.
 */
export async function mountLiveGrid(
  host: HTMLElement,
  name: string,
  signal: AbortSignal,
): Promise<() => void> {
  const load = LIVE_WORKBOOKS[name];
  if (load === undefined) throw new Error(`No live workbook named "${name}"`);
  const { workbook, data, addons } = load();
  const grid = await createGrid(host, {
    workbook,
    data,
    theme: siteGridTheme(host),
    engine: { addons: await addons?.() },
    signal,
  });
  const stop_theme = observeSiteTheme(() => grid.replaceTheme(siteGridTheme(host)));
  return () => {
    stop_theme();
    grid.destroy();
  };
}
