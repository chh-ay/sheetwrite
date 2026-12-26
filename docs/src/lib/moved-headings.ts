import formulaHeadingTargets from "../generated/formula-heading-targets.json" with { type: "json" };
import { fragmentId } from "./fragment.js";
import { MOVED_PAGES, type MovedPage } from "./moved-pages.js";

/**
 * Pages that keep their address but move some headings to topic pages. The
 * formula overview's targets are generated, so this map lives apart from
 * `moved-pages.ts`, which the docs server and deployment scripts load without
 * generated docs.
 */
export const MOVED_HEADINGS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  "/": {
    "landing-index": "/#ways",
    "landing-claims": "/#ways",
    "landing-how": "/#follow",
    "landing-stories": "/#reports",
    "landing-code": "/#code",
    "landing-engine": "/docs/start/engine-families/",
    "landing-new": "/docs/releases/",
    "landing-bench": "/docs/performance/release-comparison/",
    "landing-close": "/#ways",
  },
  "/docs/reference/formula-functions/": formulaHeadingTargets,
  "/docs/api/wasm/cell-store/": {
    "cell-store-set-row-visibility": "/docs/api/wasm/cell-store/#cell-store-change-objects",
  },
  "/docs/concepts/runtime-ownership/": {
    "document-protocol-and-storage-transactions":
      "/docs/concepts/documents-and-operations/#document-protocol-and-storage-transactions",
    "cell-values": "/docs/concepts/documents-and-operations/#cell-values",
  },
  "/docs/features/formatting/styles/": {
    cellstyle: "/docs/features/formatting/styles/#cell-styles",
  },
  "/docs/features/formatting/fonts-and-alignment/": {
    "font-family-names": "/docs/features/formatting/fonts-and-alignment/#font-and-alignment-fields",
    "vertical-alignment-in-xlsx-and-libreoffice":
      "/docs/features/formatting/fonts-and-alignment/#in-xlsx-files",
  },
  "/docs/import-export/xlsx-import/": {
    "choose-an-import-contract": "/docs/import-export/xlsx-import/#choose-how-to-import",
  },
  "/docs/frameworks/lifecycle/": {
    "pick-the-ownership-model": "/docs/frameworks/lifecycle/#choose-a-component",
    "readiness-is-generation-scoped": "/docs/frameworks/lifecycle/#when-the-grid-is-ready",
    "controlled-values-do-not-reset-the-document":
      "/docs/frameworks/lifecycle/#which-props-replace-the-grid",
    "transactions-and-persistence": "/docs/frameworks/lifecycle/#saving-changes",
    "initialization-failures": "/docs/frameworks/lifecycle/#when-sheetwrite-fails-to-start",
  },
  "/docs/frameworks/react/": { "mount-a-grid": "/docs/frameworks/react/#show-a-grid" },
  "/docs/frameworks/vue/": { "mount-a-grid": "/docs/frameworks/vue/#show-a-grid" },
  "/docs/frameworks/svelte/": { "mount-a-grid": "/docs/frameworks/svelte/#show-a-grid" },
  "/docs/frameworks/vanilla/": { "mount-a-grid": "/docs/frameworks/vanilla/#show-a-grid" },
  "/docs/start/engine-families/": {
    "the-families": "/docs/start/engine-families/#what-each-family-holds",
    "preload-families": "/docs/start/engine-families/#load-families-up-front",
  },
  "/docs/start/installation/": {
    "server-rendered-host-boundaries": "/docs/start/installation/#server-rendered-apps",
    "engine-families": "/docs/start/installation/#formulas-that-load-on-demand",
    "failure-ui-and-retries": "/docs/start/installation/#when-sheetwrite-fails-to-start",
    "optional-feature-assets": "/docs/start/installation/#optional-features",
  },
  "/docs/features/grid/context-menu/": {
    "host-owned-menu": "/docs/features/grid/context-menu/#your-own-menu",
  },
  "/docs/features/grid/toolbar-and-ribbon/": {
    "host-owned-command-state":
      "/docs/features/grid/toolbar-and-ribbon/#command-state-for-your-own-controls",
  },
  "/docs/concepts/calculation-engine/": {
    "one-engine-loaded-by-family": "/docs/concepts/calculation-engine/#one-engine-loaded-in-parts",
  },
  "/docs/features/data/persistence/": {
    "what-your-host-implements": "/docs/features/data/persistence/#what-your-app-implements",
    "document-state-and-session-state":
      "/docs/features/data/persistence/#what-a-snapshot-saves-and-what-it-does-not",
  },
  "/docs/features/formulas/authoring-and-references/": {
    "scalars-coercion-and-errors":
      "/docs/features/formulas/authoring-and-references/#values-type-conversion-and-errors",
  },
  "/docs/performance/benchmark-protocol/": {
    "release-comparison": "/docs/performance/release-comparison/",
  },
  "/docs/performance/memory/": {
    "runtime-resource-ownership": "/docs/performance/memory/#release-retained-engine-memory",
  },
  "/docs/reference/errors/": {
    "grid-engine-initialization-required": "/docs/reference/errors/#engine-initialization-required",
  },
};

/**
 * After a redirect, the new page receives the old fragment. When that heading
 * now lives on another page, or on this page under a new id, this returns its
 * address; otherwise undefined.
 */
export function forwardedHeading(
  href: string,
  hash: string,
  movedPages: Readonly<Record<string, MovedPage>> = MOVED_PAGES,
): string | undefined {
  const anchor = fragmentId(hash);
  if (anchor.length === 0) return undefined;
  const moved_heading = MOVED_HEADINGS[href]?.[anchor];
  if (moved_heading !== undefined) return moved_heading;
  for (const page of Object.values(movedPages)) {
    if (page.to !== href) continue;
    const target = page.anchors[anchor];
    if (target !== undefined && target !== `${href}#${anchor}`) return target;
  }
  return undefined;
}
