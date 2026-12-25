import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";
import SvelteCode from "../showcases/stack/svelte/code.mdx";

export const Route = createFileRoute("/svelte")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in Svelte",
      "A month's shopping in Svelte: tick what is bought, and see what is left.",
      "/svelte/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={SvelteCode}
        app="svelte"
        text="A month's shopping. Tick what is bought, and see what is left."
        title="Svelte"
      />
    </NoHydration>
  ),
});
