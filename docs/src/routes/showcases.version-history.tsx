import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import FlowersCode from "../showcases/stack/flowers/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/version-history")({
  head: () => ({
    meta: pageMeta(
      "Version history — Sheetwrite showcases",
      "A flower shop's prices over a week. Look at the sheet of any day, and bring back Wednesday's prices while Friday's new stock stays.",
      "/showcases/version-history/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={FlowersCode}
        app="flowers"
        text="A flower shop's prices. Find the day they went wrong, and bring back the ones before."
        title="Version history"
      />
    </NoHydration>
  ),
});
