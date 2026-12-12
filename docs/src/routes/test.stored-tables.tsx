import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { StoredTablesFixture } from "../test-fixtures/stored-tables/StoredTablesFixture.js";

export const Route = createFileRoute("/test/stored-tables")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: StoredTablesFixturePage,
});

function StoredTablesFixturePage() {
  return (
    <NoHydration>
      <main class="sw-test-fixture">
        <Island name="test-stored-tables" component={StoredTablesFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
