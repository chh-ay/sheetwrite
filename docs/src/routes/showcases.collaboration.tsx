import { pageMeta } from "@docs/lib/seo.js";
import { COLLABORATION_ACTORS } from "@docs/showcases/collaboration-protocol.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { CollaborationRecoveryDiagram } from "../art/diagrams.js";
import { StorageDiagram } from "../art/explain-diagrams.js";
import { COLLABORATION_PROOF_ART, DATABASE_PROOF_ART } from "../art/proof-art.js";
import { Island } from "../islands/Island.js";
import { CollaborationFaults } from "../showcases/collaboration/CollaborationFaults.js";
import { CollaborationStage } from "../showcases/collaboration/CollaborationStage.js";
import { DatabaseLab } from "../showcases/database/DatabaseLab.js";
import { DatabaseStage } from "../showcases/database/DatabaseStage.js";
import { COMPACTION } from "../showcases/database/state.js";
import { type ProofPageContent, proofTab } from "../showcases/layout/ProofPage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcaseTabsPage } from "../showcases/layout/ShowcasePage.js";
import CollaborationSnippet from "../showcases/snippets/collaboration.mdx";
import CollaborationSnippetSource from "../showcases/snippets/collaboration.mdx?source";
import DatabaseSnippet from "../showcases/snippets/database.mdx";
import DatabaseSnippetSource from "../showcases/snippets/database.mdx?source";

import artStylesheet from "../art/art.css?url";
import proofCardsStylesheet from "../styles/showcases/proof-cards.css?url";
import proofStylesheet from "../styles/showcases/proofs.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

const description =
  "Two live clients share one sequencing server. Take one offline, queue an edit and reconnect, or run a chaos test: both converge with no lost updates.";
const database_description =
  "Edit a live ledger, watch its pending write land in IndexedDB, then reopen the same durable document. The journal shows each acknowledgement as it happens.";

export const Route = createFileRoute("/showcases/collaboration")({
  head: () => ({
    meta: pageMeta(
      "Live collaboration and storage — Sheetwrite showcases",
      "Two live clients edit one workbook, offline and back, and converge with no lost updates; or save a ledger to the browser's database and reopen it.",
      "/showcases/collaboration/",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: proofStylesheet },
      { rel: "stylesheet", href: proofCardsStylesheet },
    ],
  }),
  component: CollaborationShowcase,
});

const COLLABORATION_PAGE: ProofPageContent = {
  boundary: [
    {
      concern: "Commit ordering",
      owner: "sheetwrite",
      detail:
        "SyncCoordinator: shows local edits at once, applies the server's acknowledgements in order, ignores its own edits when the server sends them back, holds versions that arrive early until the missing ones come, and rejects oversized input before applying any of it.",
    },
    {
      concern: "Presence & safe rebase",
      owner: "sheetwrite",
      detail:
        "PresenceCoordinator shares selections that are never saved; rebaseDocumentOperations moves an edit made on an old version onto the new one when that is safe, and reports a conflict instead of guessing when it is not.",
    },
    {
      concern: "Transport",
      owner: "host",
      detail:
        "The in-page server here stands in for your WebSocket or realtime channel. Sheetwrite defines the messages and ordering rules, but ships no network code.",
    },
    {
      concern: "Durable server storage",
      owner: "host",
      detail:
        "Server-side document state, revision history, and backups live in your database behind your PersistenceAdapter implementation.",
    },
    {
      concern: "Auth, authorization & deployment",
      owner: "host",
      detail:
        "Who a collaborator is, what they may edit, and where the service runs are host decisions. Presence identity is advisory UI state, never access control.",
    },
  ],
  boundaryInterfaces: [
    ["PersistenceAdapter", ["load(documentId)", "commit(request)"]],
    ["RemoteOperationSource", ["subscribe(…)"]],
  ],
  boundaryLede:
    "Everything moving on this page is the real collaboration flow running in your browser tab. The server is deliberately illustrative: the responsibilities below never move into Sheetwrite.",
  description,
  facts: [
    {
      label: "Clients",
      value: COLLABORATION_ACTORS.map((actor) => actor.displayName).join(" and "),
    },
    { label: "Ordering", value: "Server-sequenced versions" },
    { label: "Conflicts", value: "Reported, never guessed" },
  ],
  guideHref: "/docs/features/collaboration/",
  guideLabel: "Read the collaboration guide",
  slug: "collaboration",
  tabLabel: "Two clients",
  title: "Two clients, one shared history, no lost updates.",
  verification: [
    {
      title: "Both clients end the same",
      detail:
        "The server puts every commit in one order and sends it to each client, so both grids, live formulas included, end with the same cells.",
    },
    {
      title: "A retry is applied once",
      detail:
        "Drop an acknowledgement and retry with the same mutation id: the server answers duplicate, and the edit is applied once, at its original version.",
    },
    {
      title: "Keep editing offline",
      detail:
        "An offline client keeps saving its edits to its IndexedDB queue. On reconnect, the queue is sent in order through the same sync flow.",
    },
    {
      title: "Gaps and conflicts are shown",
      detail:
        'A version that arrives early waits until the missing one comes. An edit on an old version shows as a conflict; the client recovers as "Conflict and snapshot reload" in the collaboration guide describes.',
    },
    {
      title: "Big restores, all or nothing",
      detail:
        "A restore larger than one server version is sent as one batch: the server stores every version or none, and the other client applies the whole batch in one transaction.",
    },
  ],
};

const DATABASE_PAGE: ProofPageContent = {
  boundary: [
    {
      concern: "Persistence contract",
      owner: "sheetwrite",
      detail:
        "PersistenceAdapter: snapshot load plus append-only DocumentOp[] commits with applied / duplicate / conflict acknowledgements.",
    },
    {
      concern: "Durable offline queue",
      owner: "sheetwrite",
      detail:
        "IndexedDbPendingCommitStorage keeps unacknowledged local commits durable across reloads, with bounded restore.",
    },
    {
      concern: "Server database",
      owner: "host",
      detail:
        "The IndexedDB adapter on this page is demo-only. Production documents live in your database behind your own PersistenceAdapter.",
    },
    {
      concern: "Authentication & authorization",
      owner: "host",
      detail:
        "Sheetwrite never sees credentials. Identity, session, and per-document permissions are enforced by your backend before a commit is sequenced.",
    },
    {
      concern: "Transport & deployment",
      owner: "host",
      detail:
        "HTTP, WebSocket, queues, regions, backups: the adapter interface is transport-neutral by design and ships no network code.",
    },
  ],
  boundaryInterfaces: [["PersistenceAdapter", ["load(documentId)", "commit(request)"]]],
  boundaryLede:
    "This showcase runs the full save-and-reload flow against a real browser database so you can inspect it. The pieces a product must own stay explicitly yours.",
  description: database_description,
  facts: [
    { label: "Storage", value: "Browser IndexedDB" },
    { label: "Commits", value: "Append-only operations" },
    { label: "Durability", value: "Pending queue survives reload" },
  ],
  guideHref: "/docs/features/data/persistence/",
  guideLabel: "Read the persistence guide",
  slug: "database",
  tabLabel: "Durable storage",
  title: "Edit once. Reload the same durable document.",
  verification: [
    {
      title: "No lost updates",
      detail:
        "Each commit checks its base version against the stored latest version, one commit at a time. A writer on an old version gets a conflict it can recover from, so no update is lost.",
    },
    {
      title: "A retry is applied once",
      detail:
        "If an acknowledgement is lost and the client retries with the same mutation id, the server answers duplicate with the original version and applies nothing twice.",
    },
    {
      title: "Storage stays bounded",
      detail:
        "The stored operations are capped by count and by bytes. Past either cap, they fold into one compacted snapshot. Watch the gauges.",
    },
    {
      title: "Reload and carry on",
      detail:
        "Close and reopen the session, or reload this page: the saved state and the queue of unsent edits come back from IndexedDB, once.",
    },
    {
      title: "Large undo",
      detail:
        "Clearing 100,000 cells and undoing once restores them in one compressed restoreBlock commit: one history step and one server version. The commit journal shows the size before and after compression.",
    },
    {
      title: "An undo that is too large",
      detail:
        "When an undo exceeds the transaction limits, the Grid emits mutation-rejected with a resource-limit issue, drops that step and keeps older steps undoable. Try it under the 128-byte limit in the failure lab.",
    },
  ],
};

/**
 * Each tab's islands hydrate when their tab is open and are never preloaded:
 * a reader of one tab does not download the other's back end.
 */
function CollaborationShowcase() {
  return (
    <NoHydration>
      <ShowcaseTabsPage
        id="collaboration"
        label="Sync and storage"
        tabs={[
          proofTab({
            proofArt: COLLABORATION_PROOF_ART,
            explain: (
              <ShowcaseSection
                id="collaboration-faults"
                figure={<CollaborationRecoveryDiagram />}
                layout="half"
                title="Protocol faults"
              >
                <Island
                  component={CollaborationFaults}
                  hydrate="open"
                  name="showcase-collaboration-faults"
                  props={{ actors: COLLABORATION_ACTORS }}
                />
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: CollaborationSnippet,
              source: CollaborationSnippetSource,
            },
            content: COLLABORATION_PAGE,
            stage: (
              <Island
                component={CollaborationStage}
                hydrate="open"
                name="showcase-collaboration"
                props={{
                  demoLabel: `${COLLABORATION_PAGE.title} live scenario`,
                  actors: COLLABORATION_ACTORS,
                }}
              />
            ),
          }),
          proofTab({
            proofArt: DATABASE_PROOF_ART,
            explain: (
              <ShowcaseSection
                figure={<StorageDiagram />}
                id="database-failure-lab"
                layout="half"
                title="Failure lab and storage"
              >
                <Island
                  component={DatabaseLab}
                  hydrate="open"
                  name="showcase-database-lab"
                  props={{
                    maxTailRecords: COMPACTION.maxTailRecords,
                    maxTailBytes: COMPACTION.maxTailBytes,
                  }}
                />
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: DatabaseSnippet,
              source: DatabaseSnippetSource,
            },
            content: DATABASE_PAGE,
            stage: (
              <Island
                component={DatabaseStage}
                hydrate="open"
                name="showcase-database"
                props={{ demoLabel: `${DATABASE_PAGE.title} live scenario` }}
              />
            ),
          }),
        ]}
      />
    </NoHydration>
  );
}
