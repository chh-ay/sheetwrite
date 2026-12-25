import { type Component, createComponent } from "solid-js";

import type { IslandRender } from "../islands/client.js";
import type { ShowcaseIsland } from "../showcases/islands.js";

/*
 * The browser tests' fixture pages (src/routes/test.*.tsx) each run as one
 * island that mounts its fixture in the browser. The pages are prerendered
 * only in a test build (vite.config.ts, SHEETWRITE_DOCS_FIXTURES=1), so none
 * of this ships on the published site; islands/client.tsx and page-scripts.ts
 * read these entries as they read the showcases'.
 */

function with_props<Props extends object>(component: Component<Props>): IslandRender {
  // The server wrote these props from the same component's props (islands/Island.tsx).
  return (_island, props) => createComponent(component, props as Props);
}

/** Each fixture island's module and loader. */
export const TEST_FIXTURE_ISLANDS = {
  "test-xlsx": {
    source: "src/test-fixtures/xlsx/XlsxFixture.tsx",
    load: () => import("./xlsx/XlsxFixture.js").then(({ XlsxFixture }) => with_props(XlsxFixture)),
  },
  "test-xlsx-loss": {
    source: "src/test-fixtures/xlsx-loss/XlsxLossFixture.tsx",
    load: () =>
      import("./xlsx-loss/XlsxLossFixture.js").then(({ XlsxLossFixture }) =>
        with_props(XlsxLossFixture),
      ),
  },
  "test-formulas-engine": {
    source: "src/test-fixtures/formulas-engine/FormulasEngineFixture.tsx",
    load: () =>
      import("./formulas-engine/FormulasEngineFixture.js").then(({ FormulasEngineFixture }) =>
        with_props(FormulasEngineFixture),
      ),
  },
  "test-time-intelligence": {
    source: "src/test-fixtures/time-intelligence/TimeIntelligenceFixture.tsx",
    load: () =>
      import("./time-intelligence/TimeIntelligenceFixture.js").then(({ TimeIntelligenceFixture }) =>
        with_props(TimeIntelligenceFixture),
      ),
  },
  "test-model-axis": {
    source: "src/test-fixtures/model-axis/ModelAxisFixture.tsx",
    load: () =>
      import("./model-axis/ModelAxisFixture.js").then(({ ModelAxisFixture }) =>
        with_props(ModelAxisFixture),
      ),
  },
  "test-calculated-columns": {
    source: "src/test-fixtures/calculated-columns/CalculatedColumnsFixture.tsx",
    load: () =>
      import("./calculated-columns/CalculatedColumnsFixture.js").then(
        ({ CalculatedColumnsFixture }) => with_props(CalculatedColumnsFixture),
      ),
  },
  "test-hierarchies": {
    source: "src/test-fixtures/hierarchies/HierarchiesFixture.tsx",
    load: () =>
      import("./hierarchies/HierarchiesFixture.js").then(({ HierarchiesFixture }) =>
        with_props(HierarchiesFixture),
      ),
  },
  "test-stored-tables": {
    source: "src/test-fixtures/stored-tables/StoredTablesFixture.tsx",
    load: () =>
      import("./stored-tables/StoredTablesFixture.js").then(({ StoredTablesFixture }) =>
        with_props(StoredTablesFixture),
      ),
  },
  "test-data-model": {
    source: "src/test-fixtures/data-model/DataModelFixture.tsx",
    load: () =>
      import("./data-model/DataModelFixture.js").then(({ DataModelFixture }) =>
        with_props(DataModelFixture),
      ),
  },
  "test-collaboration": {
    source: "src/test-fixtures/collaboration/CollaborationFixture.tsx",
    load: () =>
      import("./collaboration/CollaborationFixture.js").then(({ CollaborationFixture }) =>
        with_props(CollaborationFixture),
      ),
  },
  "test-grid": {
    source: "src/test-fixtures/grid/GridFixture.tsx",
    load: () => import("./grid/GridFixture.js").then(({ GridFixture }) => with_props(GridFixture)),
  },
  "test-grid-memory": {
    source: "src/test-fixtures/grid-memory/GridMemoryFixture.tsx",
    load: () =>
      import("./grid-memory/GridMemoryFixture.js").then(({ GridMemoryFixture }) =>
        with_props(GridMemoryFixture),
      ),
  },
  "test-billion-cells": {
    source: "src/test-fixtures/billion-cells/BillionCellsFixture.tsx",
    load: () =>
      import("./billion-cells/BillionCellsFixture.js").then(({ BillionCellsFixture }) =>
        with_props(BillionCellsFixture),
      ),
  },
  "test-prefetch": {
    source: "src/test-fixtures/prefetch/PrefetchFixture.tsx",
    load: () =>
      import("./prefetch/PrefetchFixture.js").then(({ PrefetchFixture }) =>
        with_props(PrefetchFixture),
      ),
  },
  "test-framework-lifecycle": {
    source: "src/test-fixtures/framework-lifecycle/FrameworkLifecycleFixture.tsx",
    load: () =>
      import("./framework-lifecycle/FrameworkLifecycleFixture.js").then(
        ({ FrameworkLifecycleFixture }) => with_props(FrameworkLifecycleFixture),
      ),
  },
  "test-formula-controls": {
    source: "src/test-fixtures/formula-controls/FormulaControlsFixture.tsx",
    load: () =>
      import("./formula-controls/FormulaControlsFixture.js").then(({ FormulaControlsFixture }) =>
        with_props(FormulaControlsFixture),
      ),
  },
} as const satisfies Readonly<Record<string, ShowcaseIsland>>;

export type TestFixtureIslandName = keyof typeof TEST_FIXTURE_ISLANDS;
