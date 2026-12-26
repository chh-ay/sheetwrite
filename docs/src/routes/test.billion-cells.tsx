import "@sheetwrite/core/styles.css";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { BillionCellsFixture } from "../test-fixtures/billion-cells/BillionCellsFixture.js";

export const Route = createFileRoute("/test/billion-cells")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: () => (
    <NoHydration>
      <Island name="test-billion-cells" component={BillionCellsFixture} props={{}} />
    </NoHydration>
  ),
});
