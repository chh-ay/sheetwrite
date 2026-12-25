import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import ReactCode from "../showcases/stack/react/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/react")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in React",
      "A two-year cash plan in React: the sheet is the model, and a chart of 1,000 runs follows every change.",
      "/react/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={ReactCode}
        app="react"
        name="React"
        packages="@sheetwrite/react @sheetwrite/core"
        text="The sheet is a Sheetwrite grid, and the chart is a React component that reads it. Change a blue number or pull the flag: 1,000 runs of the plan are calculated again."
        title="A cash plan in React"
      />
    </NoHydration>
  ),
});
