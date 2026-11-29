import { pageMeta } from "@docs/lib/seo.js";
import { COLLABORATION_ACTORS } from "@docs/showcases/collaboration-protocol.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { CollaborationRecoveryDiagram } from "../art/diagrams.js";
import { COLLABORATION_PROOF_ART } from "../art/proof-art.js";
import { Island } from "../islands/Island.js";
import { CollaborationFaults } from "../showcases/collaboration/CollaborationFaults.js";
import { CollaborationStage } from "../showcases/collaboration/CollaborationStage.js";
import { ProofPage, type ProofPageContent } from "../showcases/layout/ProofPage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import CollaborationSnippet from "../showcases/snippets/collaboration.mdx";
import CollaborationSnippetSource from "../showcases/snippets/collaboration.mdx?source";

import artStylesheet from "../art/art.css?url";
import proofCardsStylesheet from "../styles/showcases/proof-cards.css?url";
import proofStylesheet from "../styles/showcases/proofs.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

const description =
  "Two live clients share one sequencing server. Take one offline, queue an edit and reconnect, or run a chaos test: both converge with no lost updates.";

export const Route = createFileRoute("/showcases/collaboration")({
  head: () => ({
    meta: pageMeta("Live collaboration — Sheetwrite showcases", description),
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
  eyebrow: "Collaboration",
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

function CollaborationShowcase() {
  return (
    <NoHydration>
      <ProofPage
        proofArt={COLLABORATION_PROOF_ART}
        explain={
          <ShowcaseSection
            id="collaboration-faults"
            figure={<CollaborationRecoveryDiagram />}
            layout="half"
            title="Protocol faults"
          >
            <Island
              component={CollaborationFaults}
              name="showcase-collaboration-faults"
              props={{ actors: COLLABORATION_ACTORS }}
            />
          </ShowcaseSection>
        }
        code={{
          title: "The code behind it",
          Snippet: CollaborationSnippet,
          source: CollaborationSnippetSource,
        }}
        content={COLLABORATION_PAGE}
        stage={
          <Island
            component={CollaborationStage}
            name="showcase-collaboration"
            props={{
              demoLabel: `${COLLABORATION_PAGE.title} live scenario`,
              actors: COLLABORATION_ACTORS,
            }}
          />
        }
      ></ProofPage>
    </NoHydration>
  );
}
