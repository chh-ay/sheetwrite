import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";
import VanillaCode from "../showcases/stack/vanilla/code.mdx";

export const Route = createFileRoute("/vanilla")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in plain TypeScript",
      "An invoice in plain TypeScript: change a quantity, and the sum follows.",
      "/vanilla/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={VanillaCode}
        app="vanilla"
        text="An invoice. Change a quantity, and the sum follows."
        title="Plain TypeScript"
      />
    </NoHydration>
  ),
});
