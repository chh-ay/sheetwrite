import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import FlatsCode from "../showcases/stack/flats/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/data-tools")({
  head: () => ({
    meta: pageMeta(
      "Filter, sort and validate a sheet — Sheetwrite showcases",
      "1,200 flats to rent, in a sheet and on a map of their town. Filter a column and the map follows; a rent that is no number is refused.",
      "/showcases/data-tools/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={FlatsCode}
        app="flats"
        text="Flats to rent in one town. Press a district, filter a column, or change a rent."
        title="Filter, sort, validate"
      />
    </NoHydration>
  ),
});
