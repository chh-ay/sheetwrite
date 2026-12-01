import { repositorySourceUrl } from "@docs/lib/repository.js";
import type { Grid } from "@sheetwrite/core";
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { ActionError, useAction } from "../../lib/use-action.js";
import { ShowcaseSection } from "../layout/ShowcaseLayout.js";
import { followLiveWorkbook } from "../lib/live-workbook.js";
import type { XlsxDownload } from "../lib/xlsx-download.js";
import { Button } from "./Button.js";

/** The Excel check that confirms what Excel shows, in docs/contributing/excel-checks.md. */
export interface ExcelCheck {
  readonly number: number;
  /** The id of the check's heading in that file. */
  readonly anchor: string;
}

/** Props of {@link ExcelDownload}, written by the route. */
export interface ExcelDownloadProps {
  /** The downloaded file's name, such as `sheetwrite-sort.xlsx`. */
  readonly filename: string;
  /** One sentence: what Excel shows when it opens the file, true to the compatibility record. */
  readonly opens: string;
  /** The check that is pending until a maintainer opens such a file in Excel. */
  readonly check: ExcelCheck;
  /** Write the saved queries as Power Query parts; this loads the queries codec on the first press. */
  readonly powerQuery?: boolean;
}

/**
 * The showcase's Download .xlsx section: it exports the page's live workbook,
 * with the reader's edits, so the reader can check the page's Excel claim in
 * Excel. The export code loads on the first press.
 */
export function ExcelDownload(props: ExcelDownloadProps) {
  const [grid, set_grid] = createSignal<Grid | null>(null);
  const [download, set_download] = createSignal<XlsxDownload | null>(null);
  const action = useAction();

  onMount(() => onCleanup(followLiveWorkbook((live) => set_grid(() => live))));

  const export_workbook = () =>
    void action.run(
      async () => {
        const live = grid();
        if (live === null) throw new Error("The workbook is still loading");
        const { downloadWorkbookXlsx: download_workbook_xlsx } =
          await import("../lib/xlsx-download.js");
        set_download(await download_workbook_xlsx(live, props.filename, props.powerQuery === true));
      },
      (cause) => `The export failed: ${cause instanceof Error ? cause.message : String(cause)}`,
    );
  const result = () => {
    const done = download();
    if (done !== null) return `${props.filename} · ${done.byteLength.toLocaleString("en")} bytes`;
    return grid() === null ? "Waiting for the workbook" : "With your edits";
  };

  return (
    <ShowcaseSection id="excel-download" title="Open it in Excel">
      <div class="sw-showcase__download">
        <Button
          aria-busy={action.pending ? true : undefined}
          data-testid="excel-download"
          disabled={grid() === null || action.pending}
          onClick={export_workbook}
        >
          <Icon name="download" />
          Download .xlsx
        </Button>
        <output class="sw-showcase__try-result" data-testid="excel-download-result">
          {result()}
        </output>
      </div>
      <p data-testid="excel-download-opens">
        {props.opens} No one has opened it in Excel yet:{" "}
        <a href={repositorySourceUrl(`docs/contributing/excel-checks.md#${props.check.anchor}`)}>
          Excel check {props.check.number}
        </a>{" "}
        is pending.
      </p>
      <Show when={(download()?.warnings.length ?? 0) > 0}>
        <ul aria-label="Export warnings" data-testid="excel-download-warnings">
          <For each={download()?.warnings}>{(warning) => <li>{warning.message}</li>}</For>
        </ul>
      </Show>
      <ActionError error={action.error} />
    </ShowcaseSection>
  );
}
