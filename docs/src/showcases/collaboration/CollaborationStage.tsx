import { isRepeatClick } from "@docs/lib/action-guard.js";
import type { ShowcaseActor } from "@docs/showcases/collaboration-protocol.js";
import { createEffect, createSignal, For, type JSX, onCleanup, onMount, Show } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
  ShowcaseStatus,
} from "../layout/ShowcaseLayout.js";
import { whenNearViewport } from "../lib/near-viewport.js";
import { Button } from "../ui/Button.js";
import {
  actionError,
  actionPending,
  atHead,
  type BatchReport,
  batchReport,
  chaos,
  CHAOS_DRAIN_MS,
  chaosAction,
  chaosError,
  chaosPending,
  CLIENT_KEYS,
  type ClientKey,
  type ClientView,
  engine,
  restoreRunning,
  serverLog,
  serverVersion,
  setEngine,
  status,
  statusDetail,
  views,
} from "./state.js";

/** Milliseconds as a short duration: sub-second stays in ms, longer reads in s. */
function format_duration(ms: number): string {
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)} s` : `${ms.toFixed(0)} ms`;
}

/** Ana and Bram, in client order. */
export type Actors = readonly [ShowcaseActor, ShowcaseActor];

const actor_of = (actors: Actors, key: ClientKey): ShowcaseActor =>
  key === "a" ? actors[0] : actors[1];

/** Where Bram's offline drill stands, as the result beside its Reconnect step. */
function reconnect_result(): string {
  const bram = views.b;
  const pending = bram.syncState?.pendingCount ?? 0;
  if (!bram.online) {
    return pending === 0
      ? "Sends his queue to the server"
      : `Sequences the ${pending} waiting ${pending === 1 ? "edit" : "edits"}`;
  }
  if (pending > 0) return "Queue is draining";
  return serverVersion() > 0 ? "Clients converged" : "Sends his queue to the server";
}

function BatchReportView(props: Readonly<{ report: BatchReport }>) {
  return (
    <div
      class="sw-clb__batch"
      data-state={props.report.passed ? "passed" : "failed"}
      data-testid="clb-batch-report"
      role="status"
    >
      <strong>
        {props.report.passed
          ? "Atomic batch passed: every version or none."
          : "The batch restore did not meet every check."}
      </strong>
      <p>
        Ana cleared 100,000 usage cells and undid it once. The undo committed{" "}
        {props.report.versions} server versions as one atomic batch ({props.report.pieces}{" "}
        operations, {(props.report.operationBytes / 1024 / 1024).toFixed(1)} MiB of document
        operations). Bram applied the batch in {props.report.peerChanges} transaction.
      </p>
      <ShowcaseReadout
        items={[
          {
            label: "Ana's billable units",
            value: `${props.report.totalBefore.toLocaleString("en-US")} → ${props.report.totalAfter.toLocaleString("en-US")}`,
          },
          {
            label: "Bram's billable units",
            value: props.report.peerTotal.toLocaleString("en-US"),
          },
          { label: "Took", value: format_duration(props.report.ms) },
        ]}
      />
    </div>
  );
}

/** Where each client is against the server head. */
function ConvergenceReadout(props: Readonly<{ actors: Actors }>) {
  const clients_at_head = () => CLIENT_KEYS.filter(atHead).length;
  return (
    <ShowcaseReadout
      items={[
        ...CLIENT_KEYS.map((key) => ({
          label: actor_of(props.actors, key).displayName,
          get value() {
            const pending = views[key].syncState?.pendingCount ?? 0;
            const version = views[key].syncState?.serverVersion ?? 0;
            return pending > 0
              ? `v${version} · ${pending} queued`
              : `v${version} · ${atHead(key) ? "caught up" : "catching up"}`;
          },
        })),
        {
          label: "Server head",
          value: (
            <span aria-live="polite" data-state={clients_at_head() === 2 ? "current" : "waiting"}>
              <span data-testid="clb-server-version">v{serverVersion()}</span>
              {clients_at_head() === 2 ? " · both caught up" : " · waiting for clients"}
            </span>
          ),
        },
      ]}
    />
  );
}

/** The chaos test's state in one line. */
function chaos_summary(): string {
  const current = chaos();
  if (current === null) return "";
  if (current.phase === "converged") {
    return `Converged: ${current.edits} edits, ${current.disconnects} disconnects, ${current.reorders} reordered broadcasts. All ${current.cells} cells match on both clients.`;
  }
  if (current.phase === "diverged") {
    return `Not converged: ${current.mismatches} of ${current.cells} cells differ.`;
  }
  if (current.phase === "timed-out") {
    return `Not settled: work was still queued or recovering after ${CHAOS_DRAIN_MS / 1000} seconds.`;
  }
  return `${current.edits} edits · ${current.disconnects} disconnects · ${current.reorders} reordered · ${(current.ms / 1000).toFixed(1)} s`;
}

/** The "Try it" bar: the offline reconnect in three steps, then the chaos test. */
function ProtocolActions() {
  const storm_busy = () => chaos()?.phase === "storm" || chaos()?.phase === "settling";
  const ready = () => status() === "ready";
  const pending = () => views.b.syncState?.pendingCount ?? 0;

  // What Ana's grid received of Bram's selection, against what it received first.
  const [first_selection, set_first_selection] = createSignal<string>();
  const [selected, set_selected] = createSignal(false);
  const [queued_offline, set_queued_offline] = createSignal(false);
  createEffect(() => {
    const message = views.a.roster[0];
    if (!ready() || message === undefined) return;
    const received = JSON.stringify(message.selections);
    if (first_selection() === undefined) set_first_selection(received);
    else if (received !== first_selection()) set_selected(true);
  });
  createEffect(() => {
    if (!views.b.online && pending() > 0) set_queued_offline(true);
  });

  return (
    <ShowcaseActions>
      <ShowcaseAction
        done={selected()}
        hint="Ana's grid marks his selection in his color, with a flag on its top border."
        title="Select a range in Bram's grid"
      />
      <ShowcaseAction
        disabled={!ready() || !views.b.online}
        done={!views.b.online}
        icon="cloud-off"
        label="Take Bram offline"
        onClick={() => engine()?.toggleOnline("b", false)}
        primary
        result={views.b.online ? "His grid stays editable offline" : "Bram is offline"}
        title="Disconnect one client"
      />
      <ShowcaseAction
        disabled={!ready() || views.b.online || actionPending()}
        done={queued_offline()}
        icon="plus"
        label={actionPending() ? "Queuing edit…" : "Queue an edit as Bram"}
        onClick={() => engine()?.sampleEdit("b")}
        result={`${pending()} ${pending() === 1 ? "edit" : "edits"} waiting in his queue`}
        title="Edit while offline"
      />
      <ShowcaseAction
        disabled={!ready() || views.b.online}
        done={queued_offline() && views.b.online && pending() === 0}
        icon="cloud"
        label="Reconnect Bram"
        onClick={() => engine()?.toggleOnline("b", true)}
        result={reconnect_result()}
        title="Reconnect and merge"
      />
      <ShowcaseAction
        disabled={chaosPending() || !ready() || storm_busy() || restoreRunning()}
        done={chaos()?.phase === "converged"}
        icon="bolt"
        label={
          chaos()?.phase === "storm"
            ? "Stress test running…"
            : chaos()?.phase === "settling"
              ? "Reconnecting…"
              : "Run a stress test"
        }
        onClick={() => {
          const current = engine();
          if (current) {
            void chaosAction.run(current.runChaos, () => "The stress test failed. Try again.");
          }
        }}
        result={
          <span
            aria-live="polite"
            data-phase={chaos()?.phase ?? "idle"}
            data-testid="clb-chaos-report"
          >
            {chaos_summary() || "Six seconds of edits, with messages dropped and out of order"}
          </span>
        }
        testId="clb-chaos"
        title="Stress the sync"
      />
    </ShowcaseActions>
  );
}

/** The band under the stage: the atomic batch, convergence and the server log. */
function ProtocolControls(props: Readonly<{ actors: Actors }>) {
  const storm_busy = () => chaos()?.phase === "storm" || chaos()?.phase === "settling";
  const ready = () => status() === "ready";

  return (
    <>
      <ShowcaseControlGroup
        description="Ana clears 100,000 usage cells and undoes it: one atomic batch of versions."
        title="Big restore"
      >
        <Button
          data-testid="clb-restore"
          disabled={!ready() || restoreRunning() || storm_busy()}
          onClick={() => engine()?.restoreUsage()}
        >
          <Icon name="undo" />
          {restoreRunning() ? "Restoring usage…" : "Clear 100,000 cells, then undo"}
        </Button>
        <Show when={batchReport()}>{(report) => <BatchReportView report={report()} />}</Show>
      </ShowcaseControlGroup>
      <ShowcaseControlGroup title="Convergence">
        <ConvergenceReadout actors={props.actors} />
      </ShowcaseControlGroup>
      <ShowcaseControlGroup title="Server decisions">
        <ol aria-live="polite" class="sw-clb__server-log" data-testid="clb-server-log">
          <For
            each={serverLog()}
            fallback={<li class="sw-clb__log-empty">Waiting for the first commit.</li>}
          >
            {(entry) => <li data-ack={entry.status}>{entry.text}</li>}
          </For>
        </ol>
      </ShowcaseControlGroup>
    </>
  );
}

interface ClientPanelProps {
  actor: ShowcaseActor;
  children: JSX.Element;
  slug: ClientKey;
  view: ClientView;
}

function ClientPanel(props: Readonly<ClientPanelProps>) {
  const connection = () => (props.view.online ? "online" : "offline");
  const pending = () => props.view.syncState?.pendingCount ?? 0;
  return (
    <article
      aria-label={`Client ${props.actor.displayName}`}
      class="sw-clb__client"
      data-client={props.slug}
      data-connection={connection()}
    >
      <header class="sw-clb__client-head">
        <span class="sw-clb__actor">{props.actor.displayName}</span>
        <span
          class="sw-clb__connection"
          data-connection={connection()}
          data-testid={`clb-${props.slug}-connection`}
        >
          {connection()}
        </span>
        <label class="sheetwrite-scope sheetwrite-choice sw-proofs-switch">
          <input
            aria-checked={props.view.online}
            aria-label={`${props.actor.displayName} online`}
            class="sheetwrite-switch"
            checked={props.view.online}
            disabled={!props.view.ready}
            onChange={(event) => engine()?.toggleOnline(props.slug, event.currentTarget.checked)}
            onClick={(event) => {
              // The second click of a double-click must not undo the first.
              if (isRepeatClick(event)) event.preventDefault();
            }}
            role="switch"
            type="checkbox"
          />
          <span aria-hidden="true">Online</span>
        </label>
      </header>

      {props.children}

      <div class="sw-clb__client-action">
        <Button
          aria-busy={actionPending() || undefined}
          disabled={!props.view.ready || actionPending()}
          onClick={() => engine()?.sampleEdit(props.slug)}
        >
          <Icon name="plus" />
          {actionPending() ? "Applying edit…" : `Add $500 to ${props.view.account}`}
        </Button>
        <p aria-live="polite">
          <span>Latest</span>
          {props.view.log[0]?.text ?? "No sync events yet."}
        </p>
      </div>

      <dl class="sw-clb__stats">
        <div>
          <dt>Version</dt>
          <dd data-testid={`clb-${props.slug}-version`}>
            v{props.view.syncState?.serverVersion ?? 0}
          </dd>
        </div>
        <div>
          <dt>Queue</dt>
          <dd
            data-state={pending() > 0 ? "queued" : undefined}
            data-testid={`clb-${props.slug}-pending`}
          >
            {pending()}
          </dd>
        </div>
        <div>
          <dt>Forecast total</dt>
          <dd data-testid={`clb-${props.slug}-total`}>{props.view.total}</dd>
        </div>
        <div class="sw-clb__presence">
          <dt>Presence</dt>
          <dd>
            <ul
              aria-label={`Collaborators visible to ${props.actor.displayName}`}
              data-testid={`clb-${props.slug}-roster`}
            >
              <For
                each={props.view.roster}
                fallback={<li class="sw-clb__presence-empty">No one yet</li>}
              >
                {(message) => <li>{message.actor.displayName ?? message.actor.id}</li>}
              </For>
            </ul>
          </dd>
        </div>
      </dl>
    </article>
  );
}

export interface CollaborationStageProps {
  readonly demoLabel: string;
  /** The two collaborators, from the route: the island imports no protocol code before its grid loads. */
  readonly actors: Actors;
}

/** The collaboration showcase's island: two live clients, one server, and the drills. */
export function CollaborationStage(props: CollaborationStageProps) {
  const hosts = {} as Record<ClientKey, HTMLDivElement>;

  onMount(() => {
    let disposed = false;
    const stop_waiting = whenNearViewport(hosts.a, () => {
      void import("./engine.js").then(
        ({ createCollaborationEngine: create_collaboration_engine }) => {
          if (!disposed) setEngine(create_collaboration_engine(hosts));
        },
      );
    });
    onCleanup(() => {
      disposed = true;
      stop_waiting();
      engine()?.dispose();
      setEngine(null);
    });
  });

  return (
    <ShowcaseStage
      actions={<ProtocolActions />}
      controls={<ProtocolControls actors={props.actors} />}
      demo={
        <section aria-label="Collaboration protocol showcase" class="sw-clb" data-state={status()}>
          <ActionError error={actionError() ?? chaosError()} />
          <div class="sw-clb__workbench">
            <For each={CLIENT_KEYS}>
              {(key) => (
                <ClientPanel actor={actor_of(props.actors, key)} slug={key} view={views[key]}>
                  <div
                    aria-label={`${actor_of(props.actors, key).displayName}'s workbook`}
                    class="sw-clb__grid"
                    data-testid={`clb-${key}-grid`}
                    ref={(element) => {
                      hosts[key] = element;
                    }}
                    role="application"
                  />
                </ClientPanel>
              )}
            </For>
          </div>
        </section>
      }
      demoActions={
        <span class="sw-clb__status" data-status={status()} data-testid="clb-status">
          <ShowcaseStatus
            tone={status() === "ready" ? "ok" : status() === "error" ? "error" : "neutral"}
          >
            {status() === "ready" ? "Live" : status() === "error" ? "Error" : "Loading"}
          </ShowcaseStatus>
          <span class="sw-clb__status-detail">{statusDetail()}</span>
        </span>
      }
      demoLabel={props.demoLabel}
      demoTitle="Shared forecast"
    />
  );
}
