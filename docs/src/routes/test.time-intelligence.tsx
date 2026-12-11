import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { TimeIntelligenceFixture } from "../test-fixtures/time-intelligence/TimeIntelligenceFixture.js";

const FIXTURE_PAGE_PADDING = "24px";

export const Route = createFileRoute("/test/time-intelligence")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: TimeIntelligenceFixturePage,
});

function TimeIntelligenceFixturePage() {
  return (
    <NoHydration>
      <main style={{ padding: FIXTURE_PAGE_PADDING }}>
        <h1>Time intelligence browser fixture</h1>
        <Island name="test-time-intelligence" component={TimeIntelligenceFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
