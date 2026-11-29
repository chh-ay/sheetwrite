// Review page for the showcase and docs diagrams; served by preview/vite.config.ts
// only, never part of the site build. `?view=diagrams` (default), `?view=parts`
// or `?view=docparts`, and `?theme=dark`.
import "../../styles/site-core.css";
import "../../styles/site-mid.css";
import "../../styles/site-tail.css";
import "../../styles/showcases/touch-targets.css";
import "../../styles/showcases/hub.css";
import "../art.css";
import { For, type JSX } from "solid-js";
import { render } from "solid-js/web";

import {
  BoundarySeam,
  CollaborationRecoveryDiagram,
  CommandModelDiagram,
  DataModelDiagram,
  DIAGRAMS,
  RecalculationDiagram,
} from "../diagrams.js";
import { DOCS_CARD_ART, DOCS_DIAGRAMS } from "../docs-art.js";
import { FEATURE_DIAGRAMS } from "../docs-feature-art.js";
import { FORMULA_DIAGRAMS } from "../docs-formula-art.js";
import { GUIDE_DIAGRAMS } from "../docs-guide-art.js";
import { MECHANISM_DIAGRAMS } from "../docs-mechanisms.js";
import { REFERENCE_DIAGRAMS } from "../docs-reference-art.js";
import { RELEASE_DIAGRAMS } from "../docs-release-art.js";
import {
  ChartReadsCellsDiagram,
  DashboardDiagram,
  EngineApiDiagram,
  FunctionEnginesDiagram,
  HostImportDiagram,
  QueriesRefreshDiagram,
  SortModesDiagram,
  StorageDiagram,
  VersionsDiagram,
} from "../explain-diagrams.js";
import {
  COLLABORATION_PROOF_ART,
  DATABASE_PROOF_ART,
  FRAMEWORK_PROOF_ART,
  VANILLA_PROOF_ART,
} from "../proof-art.js";

const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") document.documentElement.dataset.theme = "dark";

function Diagrams() {
  return (
    <main
      class="sw-hub"
      style={{
        display: "grid",
        gap: "3rem",
        "max-width": "60rem",
        margin: "0 auto",
        padding: "3rem 1.25rem",
      }}
    >
      <For each={DIAGRAMS}>
        {(diagram) => (
          <figure style={{ margin: 0, display: "grid", gap: "0.75rem" }}>
            <figcaption>
              <strong
                style={{
                  font: "600 var(--sw-text-h4)/1.3 var(--sw-font-display)",
                  color: "var(--sw-fg-strong)",
                }}
              >
                {diagram.showcase}
              </strong>
              <span style={{ color: "var(--sw-fg-muted)", "font-size": "var(--sw-text-small)" }}>
                {" "}
                · {diagram.placement}
              </span>
            </figcaption>
            <div
              style={{
                border: "1px solid var(--sw-border)",
                "border-radius": "var(--sw-radius-surface)",
                background: "var(--sw-surface-1)",
                padding: "clamp(0.75rem, 2vw, 1.5rem)",
              }}
            >
              <diagram.Diagram />
            </div>
          </figure>
        )}
      </For>
    </main>
  );
}

/** Every picture the page-pattern mockups place, each under a `data-part` name. */
function Parts() {
  const parts: readonly (readonly [string, () => JSX.Element])[] = [
    ...Object.entries(COLLABORATION_PROOF_ART).map(
      ([title, Art]) => [`proof:${title}`, Art] as const,
    ),
    ...Object.entries(VANILLA_PROOF_ART).map(([title, Art]) => [`proof:${title}`, Art] as const),
    ...Object.entries(DATABASE_PROOF_ART).map(([title, Art]) => [`proof:${title}`, Art] as const),
    ...Object.entries(FRAMEWORK_PROOF_ART).map(([title, Art]) => [`proof:${title}`, Art] as const),
    ["command-model", CommandModelDiagram],
    ["analysis", ChartReadsCellsDiagram],
    ["dashboards", DashboardDiagram],
    ["queries", QueriesRefreshDiagram],
    ["sort", SortModesDiagram],
    ["functions", FunctionEnginesDiagram],
    ["version-history", VersionsDiagram],
    ["formulas", EngineApiDiagram],
    ["database", StorageDiagram],
    ["host-rows", HostImportDiagram],
    ["data-model", DataModelDiagram],
    ["recalculation", RecalculationDiagram],
    ["collaboration-recovery", CollaborationRecoveryDiagram],
    [
      "seam:database",
      () => (
        <BoundarySeam
          interfaces={[["PersistenceAdapter", ["load(documentId)", "commit(request)"]]]}
        />
      ),
    ],
    [
      "seam:collaboration",
      () => (
        <BoundarySeam
          interfaces={[
            ["PersistenceAdapter", ["load(documentId)", "commit(request)"]],
            ["RemoteOperationSource", ["subscribe(…)"]],
          ]}
        />
      ),
    ],
  ];
  return (
    <main>
      <For each={parts}>
        {([name, Part]) => (
          <div data-part={name}>
            <Part />
          </div>
        )}
      </For>
    </main>
  );
}

/** Every docs picture, each under a `data-part` name, for the docs mockups. */
function DocParts() {
  const parts: readonly (readonly [string, () => JSX.Element])[] = [
    ...Object.entries(DOCS_CARD_ART).map(([id, Art]) => [`card:${id}`, () => <Art />] as const),
    ...Object.entries(DOCS_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
    ...Object.entries(MECHANISM_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
    ...Object.entries(FEATURE_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
    ...Object.entries(FORMULA_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
    ...Object.entries(GUIDE_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
    ...Object.entries(REFERENCE_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
    ...Object.entries(RELEASE_DIAGRAMS).map(
      ([name, Diagram]) => [`diagram:${name}`, Diagram] as const,
    ),
  ];
  return (
    <main>
      <For each={parts}>
        {([name, Part]) => (
          <div data-part={name}>
            <Part />
          </div>
        )}
      </For>
    </main>
  );
}

const views: Record<string, () => JSX.Element> = {
  diagrams: Diagrams,
  parts: Parts,
  docparts: DocParts,
};
const root = document.getElementById("root");
if (root) render(views[params.get("view") ?? "diagrams"] ?? Diagrams, root);
