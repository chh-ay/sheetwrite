import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import ReactCode from "../showcases/stack/react/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/react")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in React",
      "A React component whose numbers are cells of a spreadsheet: pull the shelf, and formulas give its price. The code runs beside it.",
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
