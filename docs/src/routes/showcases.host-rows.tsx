import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import BakeryCode from "../showcases/stack/bakery/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/host-rows")({
  head: () => ({
    meta: pageMeta(
      "A sheet over your app's own rows — Sheetwrite showcases",
      "A bakery's orders stay in the app, and a sheet shows them. Change a cake in the sheet, or pull it to the next step: both follow.",
      "/showcases/host-rows/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={BakeryCode}
        app="bakery"
        text="A bakery's orders for today. Change a cake in the sheet, or pull it to the next step."
        title="Your rows"
      />
    </NoHydration>
  ),
});
