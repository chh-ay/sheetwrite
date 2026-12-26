import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import ShoppingCode from "../showcases/stack/shopping/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/collaboration")({
  head: () => ({
    meta: pageMeta(
      "Two people in one sheet, also without a signal — Sheetwrite showcases",
      "Two people shop with one list. Take one person's signal away: both go on, and their changes join when it is back.",
      "/showcases/collaboration/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={ShoppingCode}
        app="shopping"
        text="Two people shop with one list. Press what you have, or write in either sheet."
        title="Sync"
      />
    </NoHydration>
  ),
});
