import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import ReactCode from "../showcases/stack/react/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/react")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in React",
      "A shift planner in React with a finished spreadsheet inside: close a gap, pull a shift, change a rule, and see the few lines that do it.",
      "/react/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage Code={ReactCode} app="react" name="React" />
    </NoHydration>
  ),
});
