import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import ReactCode from "../showcases/stack/react/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/react")({
  head: () => ({
    meta: pageMeta(
      "Sheetwrite in React",
      "Revenue by city and the customers behind it, in React: a bar filters the sheet, and the sheet moves the bars.",
      "/react/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={ReactCode}
        app="react"
        text="Press a city to see its customers. Change a number, and its bar follows."
        title="React"
      />
    </NoHydration>
  ),
});
