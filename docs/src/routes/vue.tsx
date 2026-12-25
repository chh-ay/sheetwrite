import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";
import VueCode from "../showcases/stack/vue/code.mdx";

export const Route = createFileRoute("/vue")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in Vue",
      "A café's week of shifts in Vue: change a time, and the hours follow.",
      "/vue/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={VueCode}
        app="vue"
        text="A café's week. Change a time, and the hours follow."
        title="Vue"
      />
    </NoHydration>
  ),
});
