import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { XlsxLossFixture } from "../test-fixtures/xlsx-loss/XlsxLossFixture.js";

export const Route = createFileRoute("/test/xlsx-loss")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: XlsxLossFixturePage,
});

function XlsxLossFixturePage() {
  return (
    <NoHydration>
      <main class="sw-test-fixture">
        <Island name="test-xlsx-loss" component={XlsxLossFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
