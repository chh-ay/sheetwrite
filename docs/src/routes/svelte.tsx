import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";
import SvelteCode from "../showcases/stack/svelte/code.mdx";

export const Route = createFileRoute("/svelte")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in Svelte",
      "A family's month in Svelte: what was planned and what was spent, drawn as fields.",
      "/svelte/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={SvelteCode}
        app="svelte"
        text="A family's month. Press a field to find it in the sheet, or change what was spent."
        title="Svelte"
      />
    </NoHydration>
  ),
});
