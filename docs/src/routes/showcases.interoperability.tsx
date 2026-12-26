import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import LisbonCode from "../showcases/stack/lisbon/code.mdx";
import { stackLinks, StackPage } from "../showcases/stack/StackPage.js";

export const Route = createFileRoute("/showcases/interoperability")({
  head: () => ({
    meta: pageMeta(
      "Open and save Excel files — Sheetwrite showcases",
      "A weekend in Lisbon as a workbook with three sheets. Change it, save it as .xlsx, or open your own Excel file in the browser.",
      "/showcases/interoperability/",
    ),
    links: stackLinks,
  }),
  component: () => (
    <NoHydration>
      <StackPage
        Code={LisbonCode}
        app="lisbon"
        text="A weekend away as a workbook. Change it, save it, or open your own file."
        title="Excel files"
      />
    </NoHydration>
  ),
});
