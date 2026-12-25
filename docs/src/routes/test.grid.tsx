import "@sheetwrite/core/styles.css";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { GridFixture } from "../test-fixtures/grid/GridFixture.js";

/** A small grid on its own, for test/browser/grid.spec.ts. */
export const Route = createFileRoute("/test/grid")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: GridPage,
});

function GridPage() {
  return (
    <NoHydration>
      <main>
        <Island name="test-grid" component={GridFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
