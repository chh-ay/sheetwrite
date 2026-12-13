import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { CalculatedColumnsFixture } from "../test-fixtures/calculated-columns/CalculatedColumnsFixture.js";

const FIXTURE_PAGE_PADDING = "24px";

export const Route = createFileRoute("/test/calculated-columns")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: CalculatedColumnsFixturePage,
});

function CalculatedColumnsFixturePage() {
  return (
    <NoHydration>
      <main style={{ padding: FIXTURE_PAGE_PADDING }}>
        <h1>Calculated columns browser fixture</h1>
        <Island name="test-calculated-columns" component={CalculatedColumnsFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
