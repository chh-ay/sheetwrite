import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import ReactCode from "../showcases/stack/react/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/react")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in React",
      "One React component and the app it makes, side by side: state filters the grid, and edits in the grid come back as state.",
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
