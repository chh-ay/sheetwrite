import "@sheetwrite/core/styles.css";
import { createGrid } from "@sheetwrite/core";

import { observeSiteTheme } from "../lib/site-theme.js";
import { siteGridTheme } from "../showcases/site-grid-theme.js";
import type { LiveWorkbook } from "./live-workbooks.js";

/**
 * Mounts a live grid in `host`, in the site's theme, and follows theme
 * changes. Resolves the teardown; rejects when `signal` gives the start up.
 */
export async function mountLiveGrid(
  host: HTMLElement,
  { workbook, data, addons }: LiveWorkbook,
  signal: AbortSignal,
): Promise<() => void> {
  const grid = await createGrid(host, {
    workbook,
    data,
    theme: siteGridTheme(host),
    config: { toolbar: false, freezeBars: false },
    engine: { addons: await addons?.() },
    signal,
  });
  const stop_theme = observeSiteTheme(() => grid.replaceTheme(siteGridTheme(host)));
  return () => {
    stop_theme();
    grid.destroy();
  };
}
