import type {
  ChangeReading,
  HistoryScenario,
  HistorySnapshot,
} from "@docs/showcases/scenarios/version-history.js";
import { For, Show } from "solid-js";

import { ActionError } from "../../lib/use-action.js";
import {
  ShowcaseAction,
  ShowcaseActions,
  ShowcaseControlGroup,
  ShowcaseReadout,
  ShowcaseStage,
  ShowcaseStatus,
} from "../layout/ShowcaseLayout.js";
import { createLiveScenario, createScenarioAction } from "../lib/live-scenario.js";
import { ControlActions, ControlButton, DemoGrid } from "../ui/feature-controls.js";

export interface VersionHistoryStageProps {
  /** The approved version every compare starts from. */
  readonly baselineName: string;
  /** The teammate who edits from the second client. */
  readonly teammate: string;
  readonly rowsUsed: number;
}

function ChangeList(props: {
  readonly changes: readonly ChangeReading[];
  readonly baselineName: string;
}) {
  return (
    <Show
      fallback={
        <ShowcaseStatus tone="neutral">No changes since {props.baselineName}</ShowcaseStatus>
      }
      when={props.changes.length > 0}
    >
      <ol class="sw-feature-changes" data-testid="history-changes">
        <For each={props.changes}>
          {(change) => (
            <li>
              <code>{change.cell}</code>
              <span>
                {change.before} → <strong>{change.after}</strong>
              </span>
              <small>{change.author}</small>
            </li>
          )}
        </For>
      </ol>
    </Show>
  );
}

/** The version history showcase's island: a shared budget, its versions and restores. */
export function VersionHistoryStage(props: VersionHistoryStageProps) {
  const live = createLiveScenario<HistoryScenario, HistorySnapshot>(() =>
    import("./boot.js").then(
      ({ createVersionHistoryScenario: create_version_history_scenario }) =>
        create_version_history_scenario,
    ),
  );
  const action = createScenarioAction(live.scenario);
  // Before the archive opens, the row its baseline version fills waits with "…".
  const versions = () => live.snapshot()?.versions ?? [{ label: props.baselineName, author: "…" }];

  const change_count = () => live.snapshot()?.changes?.length;

  return (
    <ShowcaseStage
      actions={
        <ShowcaseActions>
          <ShowcaseAction
            disabled={action.disabled()}
            icon="formula"
            label="Raise Marketing by 15%"
            onClick={() => void action.run("Your edit", (current) => current.editAsYou())}
            primary
            result="Your edit to Q2, sent to the server"
            title="Make an edit"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="users"
            label={`${props.teammate} cuts Travel in Q3–Q4`}
            onClick={() => void action.run("Sam's edit", (current) => current.editAsSam())}
            result={
              <>
                Document version{" "}
                <span data-testid="history-server-version">
                  {live.snapshot()?.serverVersion ?? 0}
                </span>
              </>
            }
            title="Let a teammate edit"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="compare"
            label={`Compare with ${props.baselineName}`}
            onClick={() => void action.run("Compare", (current) => current.compareWithBaseline())}
            result={
              change_count() === undefined
                ? "Lists each changed cell and its author"
                : `${change_count()} ${change_count() === 1 ? "cell" : "cells"} changed`
            }
            title="Compare two versions"
          />
          <ShowcaseAction
            disabled={action.disabled()}
            icon="restore"
            label="Restore Q3 and Q4"
            onClick={() => void action.run("Restore", (current) => current.restoreSecondHalf())}
            result="One undoable change, for both clients"
            title="Restore part of a version"
          />
        </ShowcaseActions>
      }
      controls={
        <>
          <ShowcaseControlGroup
            description={`Changed cells since ${props.baselineName}, before and after, and who changed each.`}
            title="Changes"
          >
            <Show
              fallback={<ShowcaseStatus tone="neutral">Compare to list the changes</ShowcaseStatus>}
              when={live.snapshot()?.changes}
            >
              {(changes) => <ChangeList baselineName={props.baselineName} changes={changes()} />}
            </Show>
            <ActionError error={action.error()} />
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description="Newest first. Review › Version History in the ribbon opens the same list."
            title="Versions"
          >
            <ShowcaseReadout
              items={versions().map((version) => ({
                label: version.label,
                value: version.author,
              }))}
            />
            <ControlActions>
              <ControlButton
                disabled={action.disabled()}
                icon="save"
                onClick={() => void action.run("Save version", (current) => current.saveVersion())}
              >
                Save version
              </ControlButton>
            </ControlActions>
          </ShowcaseControlGroup>
          <ShowcaseControlGroup
            description={`Bring back all of ${props.baselineName}, also as one undoable change.`}
            title="Restore everything"
          >
            <ControlActions>
              <ControlButton
                disabled={action.disabled()}
                icon="restore"
                onClick={() => void action.run("Restore", (current) => current.restoreSheet())}
              >
                Restore the whole sheet
              </ControlButton>
            </ControlActions>
          </ShowcaseControlGroup>
        </>
      }
      demo={
        <>
          <DemoGrid
            host={live.host}
            label="Budget workbook"
            rows={props.rowsUsed}
            testId="history-grid"
          />
          <ActionError error={live.error()} />
        </>
      }
      demoLabel="Live budget with version history"
    />
  );
}
