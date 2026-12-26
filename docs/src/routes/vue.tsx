import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";
import VueCode from "../showcases/stack/vue/code.mdx";

export const Route = createFileRoute("/vue")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in Vue",
      "A café's week in Vue: who works when. Fill a gap, or pull a shift longer.",
      "/vue/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={VueCode}
        app="vue"
        text="A café's week: who works when. Fill a gap, or pull a shift longer."
        title="Vue"
      />
    </NoHydration>
  ),
});
