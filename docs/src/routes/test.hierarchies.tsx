import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { HierarchiesFixture } from "../test-fixtures/hierarchies/HierarchiesFixture.js";

const FIXTURE_PAGE_PADDING = "24px";

export const Route = createFileRoute("/test/hierarchies")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: HierarchiesFixturePage,
});

function HierarchiesFixturePage() {
  return (
    <NoHydration>
      <main style={{ padding: FIXTURE_PAGE_PADDING }}>
        <h1>Hierarchies browser fixture</h1>
        <Island name="test-hierarchies" component={HierarchiesFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
