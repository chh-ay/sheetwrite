import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import CellPicture from "../cell/CellPicture.js";
import { Island } from "../islands/Island.js";
import { InteropStage } from "../showcases/interop/InteropStage.js";
import { InteropLabs } from "../showcases/interop/labs/InteropLabs.js";
import { SpillProof } from "../showcases/interop/SpillProof.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";
import InteroperabilitySnippet from "../showcases/snippets/interoperability.mdx";
import InteroperabilitySnippetSource from "../showcases/snippets/interoperability.mdx?source";

import artStylesheet from "../art/art.css?url";
import stylesheet from "../styles/showcases/interoperability.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";
import workbookStylesheet from "@docs/styles/showcase-workbook.css?url";

const description =
  "XLSX round-trips, independent fixture files, CSV/TSV, fidelity warnings and resource limits, all running Sheetwrite's published APIs in your browser.";

export const Route = createFileRoute("/showcases/interoperability")({
  head: () => ({
    meta: pageMeta(
      "Spreadsheet interoperability — Sheetwrite showcases",
      description,
      "/showcases/interoperability/",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: stylesheet },
      { rel: "stylesheet", href: workbookStylesheet },
    ],
  }),
  component: InteroperabilityShowcase,
});

function InteroperabilityShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        code={{
          title: "The code behind it",
          Snippet: InteroperabilitySnippet,
          source: InteroperabilitySnippetSource,
        }}
        explain={
          <ShowcaseSection
            figure={<CellPicture name="airport" />}
            id="interoperability-flow"
            title="Where a file goes, and where it stops"
          >
            <p>
              An XLSX file goes through unzip with limits, then XML parsing, into a workbook the
              grid shows. A hostile or oversized file stops at unzip or parsing with a typed error,{" "}
              <code>xlsx-import-failed</code> or <code>xlsx-resource-limit</code>, and nothing is
              imported.
            </p>
            <p>
              Export writes XLSX, CSV or TSV. Import and export both list anything not kept, by code
              and cell.
            </p>
          </ShowcaseSection>
        }
        guide={{
          href: "/docs/import-export/xlsx-export/",
          label: "Read the XLSX interchange guide",
        }}
        id="interoperability"
        stage={<Island component={InteropStage} name="showcase-interop" props={{}} />}
        task="Open a workbook, edit it, then save it as .xlsx and open it again. Every cell is compared."
      >
        <Island component={SpillProof} name="showcase-interop-spill" props={{}} />
        <Island component={InteropLabs} name="showcase-interop-labs" props={{}} />
      </ShowcasePage>
    </NoHydration>
  );
}
