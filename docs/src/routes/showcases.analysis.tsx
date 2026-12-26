import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import IceCreamCode from "../showcases/stack/ice/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/analysis")({
  head: () => ({
    meta: pageMeta(
      "A pivot table and its chart — Sheetwrite showcases",
      "An ice cream shop's summer in a pivot table and its chart. Press the weather: the pivot filters, and each flavour's cone grows or shrinks.",
      "/showcases/analysis/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={IceCreamCode}
        app="ice"
        text="An ice cream shop's summer. Press the weather to see what sells."
        title="Analysis"
      />
    </NoHydration>
  ),
});
