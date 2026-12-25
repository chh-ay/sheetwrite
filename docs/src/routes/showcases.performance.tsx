import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";
import WeatherCode from "../showcases/stack/weather/code.mdx";

export const Route = createFileRoute("/showcases/performance")({
  head: () => ({
    meta: pageMeta(
      "A million rows in the browser — Sheetwrite showcases",
      "A sheet of a million rows: the weather of each minute, over one picture of them all. Press any day, and the sheet is there.",
      "/showcases/performance/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={WeatherCode}
        app="weather"
        text="A million minutes of weather, calculated for this page, one row each. Press any day."
        title="Performance"
      />
    </NoHydration>
  ),
});
