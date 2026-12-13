import "@sheetwrite/core/styles.css";
import "@sheetwrite/core/shell.css";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { FormulaControlsFixture } from "../test-fixtures/formula-controls/FormulaControlsFixture.js";

const PAGE_STYLE = { padding: "16px" };

/** The name box and formula bar outside a shell, for test/browser/formula-controls.spec.ts. */
export const Route = createFileRoute("/test/formula-controls")({
  head: () => ({ meta: [{ name: "robots", content: "noindex, nofollow" }] }),
  component: FormulaControlsPage,
});

function FormulaControlsPage() {
  return (
    <NoHydration>
      <main style={PAGE_STYLE}>
        <Island name="test-formula-controls" component={FormulaControlsFixture} props={{}} />
      </main>
    </NoHydration>
  );
}
