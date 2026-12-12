import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { ModelAxisFixture } from "../test-fixtures/model-axis/ModelAxisFixture.js";

const FIXTURE_PAGE_PADDING = "24px";

export const Route = createFileRoute("/test/model-axis")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: ModelAxisFixturePage,
});

function ModelAxisFixturePage() {
  return (
    <NoHydration>
      <main style={{ padding: FIXTURE_PAGE_PADDING }}>
        <h1>Model pivot items browser fixture</h1>
        <Island name="test-model-axis" component={ModelAxisFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
