import type { CreateGridOptions, Grid } from "@sheetwrite/core";

import { RUNNABLE_IMPORTS, type RunnableImport } from "../lib/runnable-code.js";
import { siteGridTheme } from "../showcases/site-grid-theme.js";
import { type PackageExports, type PlaygroundRuntime, RUNTIME_KEY } from "./runtime-contract.js";

import coreStylesUrl from "@sheetwrite/core/styles.css?url";

/**
 * The module side of a runnable example. It runs inside the example's frame,
 * not in the page: the build bundles it on its own (as a worker bundle, see
 * run-example.ts), and the frame imports it by its address, so the page
 * never loads the engine and the frame gets its own copy of every package
 * the example imports. Each run starts in a new frame, so an example can
 * choose its engine, and a reset leaves nothing behind.
 */

/** The grids the example made, each with the theme the example gave it. */
const grids = new Map<Grid, CreateGridOptions["theme"]>();

/** A stylesheet in the frame, resolved once it has loaded. */
function link_stylesheet(href: string): Promise<void> {
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = href;
  const loaded = new Promise<void>((resolve, reject) => {
    link.addEventListener("load", () => resolve(), { once: true });
    link.addEventListener("error", () => reject(new Error(`Could not load ${href}`)), {
      once: true,
    });
  });
  document.head.append(link);
  return loaded;
}

/**
 * Core with the site's grid theme as the default, so the example's grid
 * matches the page in light and dark. A theme the example passes still wins.
 */
async function core_with_site_theme(): Promise<PackageExports> {
  const core = await import("@sheetwrite/core");
  return {
    ...core,
    createGrid: async (host: HTMLElement, options: CreateGridOptions): Promise<Grid> => {
      const grid = await core.createGrid(host, {
        ...options,
        theme: { ...siteGridTheme(), ...options.theme },
      });
      grids.set(grid, options.theme);
      return grid;
    },
  };
}

/** The packages an example can import, and how the frame loads each one. */
const PACKAGES: Readonly<Record<RunnableImport, () => Promise<PackageExports>>> = {
  "@sheetwrite/core": core_with_site_theme,
  "@sheetwrite/core/styles.css": async () => {
    await link_stylesheet(coreStylesUrl);
    return {};
  },
  "@sheetwrite/charts": () => import("@sheetwrite/charts"),
};

/** Whether a runnable example may import `specifier`. */
function is_runnable_import(specifier: string): specifier is RunnableImport {
  return (RUNNABLE_IMPORTS as readonly string[]).includes(specifier);
}

async function load_packages(
  specifiers: readonly string[],
): Promise<ReadonlyMap<string, PackageExports>> {
  const runnable = specifiers.filter(is_runnable_import);
  const unknown = specifiers.find((specifier) => !is_runnable_import(specifier));
  if (unknown !== undefined) {
    throw new Error(
      `Try it can import only ${RUNNABLE_IMPORTS.join(", ")}. This example imports ${unknown}.`,
    );
  }
  const loaded = await Promise.all(
    runnable.map(async (specifier) => [specifier, await PACKAGES[specifier]()] as const),
  );
  return new Map(loaded);
}

function apply_site_theme(): void {
  for (const [grid, theme] of grids) grid.setTheme({ ...siteGridTheme(), ...theme });
}

Reflect.set(globalThis, RUNTIME_KEY, {
  loadPackages: load_packages,
  applySiteTheme: apply_site_theme,
} satisfies PlaygroundRuntime);
