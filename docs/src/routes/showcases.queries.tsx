import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import SignupsCode from "../showcases/stack/signups/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/queries")({
  head: () => ({
    meta: pageMeta(
      "Saved queries — Sheetwrite showcases",
      "A class trip's sign-ups come as a CSV file with tests and duplicates. A saved query tidies them up in four steps, and the sheet counts the meals.",
      "/showcases/queries/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={SignupsCode}
        app="signups"
        text="A class trip's sign-ups, tidied up in four steps. Switch one off to see what it does."
        title="Saved queries"
      />
    </NoHydration>
  ),
});
