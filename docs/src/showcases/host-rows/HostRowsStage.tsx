import { errorText } from "@docs/lib/errors.js";
import { applyHostProjection, type HostEntity } from "@docs/showcases/host-rows-store.js";
import type { RowBridgeProjection } from "@sheetwrite/core";
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
} from "../layout/ShowcaseLayout.js";
import { flashCells } from "../lib/grid-view.js";
import { whenNearViewport } from "../lib/near-viewport.js";
import { Button } from "../ui/Button.js";
import { INITIAL_ACCOUNTS, LEAD_IMPORT_ROWS } from "./accounts.js";
import type { AccountsGrid, ImportTiming } from "./boot.js";

const HOST_PREVIEW_ROWS = 120;
/** The ARR column and the region column, as the grid numbers them. */
const ARR_COL = 1;
const REGION_COL = 2;
const FILTER_REGION = "North";
/** Delta log entries kept, newest first. */
const LOG_LIMIT = 8;
const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});

interface DeltaLogEntry {
  readonly id: number;
  readonly status: string;
  readonly text: string;
}

/** One line per projection: what moved, named by account ID. */
function describe_projection(projection: RowBridgeProjection<string>): string {
  const details = projection.deltas.slice(0, 3).map((delta) => {
    if (delta.kind === "cell") {
      const value = delta.cell.next;
      return `${delta.cell.rowId} · ${delta.cell.columnKey} → ${value?.kind === "literal" ? String(value.value) : "formula"}`;
    }
    if (delta.kind === "row-structure") {
      const ids = delta.action === "insert" ? delta.inserted : delta.removed;
      const count = ids.length.toLocaleString("en");
      return `${delta.action} ${count} ${ids.length === 1 ? "row" : "rows"} · ${ids.slice(0, 3).join(", ")}${ids.length > 3 ? "…" : ""}`;
    }
    // The remaining kinds carry no host row value: name what actually moved.
    if (delta.kind === "metadata") return `${delta.metadata} metadata · no host value changed`;
    if (delta.kind === "host-action") return `${delta.action} · sheet action for the host`;
    if (delta.kind === "unprojectable") return `no row-space meaning · ${delta.reason}`;
    return `${delta.kind} · ${delta.cells.length.toLocaleString("en")} cells`;
  });
  const summary =
    details.join("; ") ||
    (projection.status === "rejected"
      ? "Write rejected · the host record keeps its stored value"
      : "No host values changed.");
  return `${summary}${projection.deltas.length > 3 ? ` · ${projection.deltas.length.toLocaleString("en")} deltas in total` : ""}`;
}

/** The host rows showcase's island: the accounts grid beside the app's own store. */
export function HostRowsStage() {
  let host!: HTMLDivElement;
  const [accounts, set_accounts] = createSignal<AccountsGrid | null>(null);
  const [error, set_error] = createSignal<string | null>(null);
  const [entities, set_entities] = createSignal(
    new Map(INITIAL_ACCOUNTS.map((row) => [row.id, row])),
  );
  const [log, set_log] = createSignal<DeltaLogEntry[]>([]);
  const [import_result, set_import_result] = createSignal<ImportTiming | null>(null);
  const [sorted, set_sorted] = createSignal(false);
  const [filtered, set_filtered] = createSignal(false);
  let log_sequence = 0;

  const apply_projection = (projection: RowBridgeProjection<string>) => {
    const text = describe_projection(projection);
    set_log((entries) =>
      [{ id: log_sequence++, status: projection.status, text }, ...entries].slice(0, LOG_LIMIT),
    );
    set_entities((current) => applyHostProjection(current, projection));
  };

  onMount(() => {
    let disposed = false;
    const stop_waiting = whenNearViewport(host, () => {
      import("./boot.js")
        .then(({ startAccountsGrid: start_accounts_grid }) =>
          start_accounts_grid(host, { onProjection: apply_projection }),
        )
        .then((started) => {
          if (disposed) return started.dispose();
          set_accounts(started);
        })
        .catch((cause: unknown) => {
          if (!disposed) set_error(errorText(cause));
        });
    });
    onCleanup(() => {
      disposed = true;
      stop_waiting();
      accounts()?.dispose();
    });
  });

  const ready = () => accounts() !== null;
  const grid = () => accounts()?.grid;
  const arr = () => [...entities().values()].reduce((total, row) => total + row.amount, 0);
  const remote_update = () => {
    const account = entities().get("account-001");
    const current = grid();
    if (!account || !current) return;
    current.applyRemoteOperations([
      {
        op: "set",
        addr: { sheet: "sheet1", row: 0, col: ARR_COL },
        value: { kind: "literal", value: account.amount + 15_000 },
      },
    ]);
    flashCells(current, [
      {
        sheet: "sheet1",
        start: { row: 0, col: ARR_COL },
        end: { row: 0, col: ARR_COL },
      },
    ]);
  };
  const sort_view = () => {
    grid()?.setViewSort(sorted() ? [] : [{ col: ARR_COL, ascending: false }]);
    set_sorted((current) => !current);
  };
  const filter_view = () => {
    if (filtered()) grid()?.setColumnFilter(REGION_COL, null);
    else grid()?.filterBy(REGION_COL, FILTER_REGION);
    set_filtered((current) => !current);
  };
  const import_leads = () => {
    const current = accounts();
    if (!current || import_result()) return;
    set_import_result(current.importLeads(entities().size));
  };

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={!ready()}
            icon="sort-desc"
            label={sorted() ? "Unsort the view" : "Sort the view by ARR"}
            onClick={sort_view}
            pressed={sorted()}
            primary
            result={`Store still starts with ${entities().values().next().value?.name ?? "…"}`}
            title="Sort in the grid only"
          />
          <ShowcaseAction
            disabled={!ready()}
            icon="filter"
            label={`Show ${FILTER_REGION} only`}
            onClick={filter_view}
            pressed={filtered()}
            result={`Store keeps ${entities().size.toLocaleString("en")} accounts`}
            title="Filter in the grid only"
          />
          <ShowcaseAction
            disabled={!ready() || !entities().has("account-001")}
            icon="refresh"
            label="Send a remote update"
            onClick={remote_update}
            result={log()[0]?.text ?? "Or type a new ARR in column B"}
            title="Change the store from outside"
          />
          <ShowcaseAction
            disabled={!ready() || import_result() !== null}
            icon="upload"
            label={
              import_result()
                ? `${LEAD_IMPORT_ROWS.toLocaleString("en")} leads imported`
                : `Import ${LEAD_IMPORT_ROWS.toLocaleString("en")} leads`
            }
            onClick={import_leads}
            result={
              <span data-testid="host-import-timing">
                {import_result()
                  ? `${import_result()?.insertMs.toFixed(1)} ms · ${import_result()?.batches} commits`
                  : "One insert, then the values load in batches"}
              </span>
            }
            testId="host-import-leads"
            title="Load a large batch"
          />
        </ShowcaseActions>
      }
      controls={
        <>
          <ShowcaseControlGroup
            description="The app's total, summed from its own store, not from the grid."
            title="Host store"
          >
            <ShowcaseReadout
              items={[
                {
                  label: "Host-owned ARR",
                  value: (
                    <output aria-live="polite" data-testid="host-arr-total">
                      <strong>{money.format(arr())}</strong>
                    </output>
                  ),
                },
                { label: "Accounts", value: entities().size.toLocaleString("en") },
              ]}
            />
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description="Rows the grid adds or removes get or lose a host ID."
            title="Rows"
          >
            <Button disabled={!ready()} onClick={() => grid()?.insertRows(1)}>
              <Icon name="plus" />
              Insert row
            </Button>
            <Button disabled={!ready()} onClick={() => grid()?.removeRows(1)}>
              <Icon name="minus" />
              Delete row
            </Button>
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description="The host can refuse a write, or store another value than the one sent."
            title="Write policy"
          >
            <Button disabled={!ready()} onClick={() => accounts()?.rejectNextEdit()}>
              <Icon name="shield" />
              Reject next edit
            </Button>
            <Button disabled={!ready()} onClick={() => accounts()?.transformedAccept()}>
              <Icon name="check" />
              Transformed accept
            </Button>
          </ShowcaseControlGroup>
        </>
      }
      demo={
        <div class="host-rows-showcase" data-testid="host-rows-showcase">
          <div
            class="sheetwrite host-rows-grid sw-showcase__grid"
            ref={(element) => {
              host = element;
            }}
          />
          <ActionError error={error()} />
          <HostState entities={entities()} log={log()} />
        </div>
      }
      demoLabel="Live CRM workbook"
      demoTitle="Accounts"
    />
  );
}

/** The app's own state beside the Grid: the account store and the deltas it received. */
function HostState(
  props: Readonly<{ entities: ReadonlyMap<string, HostEntity>; log: readonly DeltaLogEntry[] }>,
) {
  const rows = () => [...props.entities.values()].slice(0, HOST_PREVIEW_ROWS);
  return (
    <section aria-label="Host-owned state" class="host-row-proof">
      <div class="host-row-panel">
        <header>
          <h2>Account store</h2>
          <span data-testid="host-record-count">
            {props.entities.size.toLocaleString("en")} records
            {props.entities.size > HOST_PREVIEW_ROWS
              ? ` · first ${HOST_PREVIEW_ROWS.toLocaleString("en")} shown`
              : ""}
          </span>
        </header>
        {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- the table scrolls, so it takes a tab stop and keyboard users can scroll it. */}
        <div aria-label="Account store" class="host-row-table-scroll" role="region" tabindex="0">
          <table data-testid="host-entity-list">
            <thead>
              <tr>
                <th>Account / ID</th>
                <th>ARR</th>
                <th>Owner / region</th>
                <th>Stage</th>
              </tr>
            </thead>
            <tbody>
              <For each={rows()}>
                {(row) => (
                  <tr data-account-id={row.id}>
                    <td>
                      <strong>{row.name}</strong>
                      <code>{row.id}</code>
                    </td>
                    <td>{money.format(row.amount)}</td>
                    <td>
                      {row.owner}
                      <small>{row.region}</small>
                    </td>
                    <td>
                      <span class="host-row-stage-pill" data-stage={row.stage}>
                        {row.stage}
                      </span>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </div>
      <div class="host-row-panel host-row-events">
        <header>
          <h2>Delta log</h2>
          <span>{props.log.length} recent</span>
        </header>
        <ol aria-live="polite" data-testid="host-delta-log">
          <For each={props.log}>
            {(entry) => (
              <li data-status={entry.status}>
                <strong>{entry.status}</strong>
                <span>{entry.text}</span>
              </li>
            )}
          </For>
        </ol>
        <Show when={props.log.length === 0}>
          <p class="host-row-empty">
            Run a remote update, edit an ARR cell, or reject a write. Its account delta appears
            here.
          </p>
        </Show>
      </div>
    </section>
  );
}
