import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import LeagueCode from "../showcases/stack/league/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/spreadsheet")({
  head: () => ({
    meta: pageMeta(
      "Spreadsheet app — Sheetwrite showcases",
      "A full spreadsheet app in the browser, with an Excel-style ribbon, formula bar and sheet tabs. In its football league, a typed score sorts the table and moves the chart.",
      "/showcases/spreadsheet/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={LeagueCode}
        app="league"
        text="A football league. Type the missing score, and the table sorts itself."
        title="The spreadsheet app"
      />
    </NoHydration>
  ),
});
