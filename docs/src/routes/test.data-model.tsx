import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { DataModelFixture } from "../test-fixtures/data-model/DataModelFixture.js";

const FIXTURE_PAGE_PADDING = "24px";

export const Route = createFileRoute("/test/data-model")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: DataModelFixturePage,
});

function DataModelFixturePage() {
  return (
    <NoHydration>
      <main style={{ padding: FIXTURE_PAGE_PADDING }}>
        <h1>Data model browser fixture</h1>
        <Island name="test-data-model" component={DataModelFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
