import { colToA1 } from "../a1.js";
import { cellDisplayText } from "../cell-input.js";
import { shownNumberFormat } from "../cell-look.js";
import { h } from "../dom.js";
import { dropdown } from "../dropdown.js";
import { isGeneralCode } from "../number-format-kind.js";
import { gridFromSnapshot } from "../persistence.js";
import type { SyncCoordinator } from "../sync.js";
import type { Column } from "../types/cell.js";
import type { Grid, GridPanel } from "../types/grid.js";
import type { Style } from "../types/style.js";
import {
  HISTORY_DIFF_NONE,
  type HistoryDiffCell,
  type HistoryDiffCursor,
  HistoryDiffFlag,
  type HistoryDiffLines,
  type HistoryDiffPage,
} from "../version-history/diff.js";
import type { HistoryAddonOptions } from "../version-history/panel-contract.js";
import type { HistoryRestoreScope } from "../version-history/restore.js";
import type { HistoryVersion } from "../version-history/types.js";
import {
  countText,
  fieldList,
  SHEET_FIELD_WORDS,
  STYLE_FIELD_WORDS,
  WORKBOOK_FIELD_WORDS,
} from "./field-words.js";
import {
  panelActions,
  panelButton,
  panelCard,
  panelField,
  panelList,
  panelMeta,
  panelNote,
  panelSection,
  panelStatus,
  panelTextInput,
  rejectionMessage,
} from "./panel-dom.js";
import { formatRangeText, parseRangeText, type RangeTextSheet } from "./range-text.js";

const PAGE_SIZE = 50;
const UNNAMED = "Automatic version";
const WHEN = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
/** General shows up to 15 significant digits; the panel adds the locale's grouping. */
const GENERAL_DIGITS = 15;
const SHEET_CHANGE: Readonly<Record<"added" | "removed", string>> = {
  added: "Sheet added",
  removed: "Sheet removed",
};
const CELL_CHANGE = { added: "Added", removed: "Removed", changed: "Changed" } as const;

/**
 * A cell of one version as the grid shows it: the formula, or the value in
 * the cell's number format. A General number gets the locale's grouping, so
 * 45000 reads 45,000.
 */
function cell_text(cell: HistoryDiffCell | null, column: Column | undefined): string {
  if (cell === null) return "Empty";
  if (cell.formula !== undefined) return cell.formula;

  const { value } = cell;
  if (value === null || value === "") return "Empty";

  const format = shownNumberFormat(cell.style ?? null, column);
  if (typeof value === "number" && isGeneralCode(format)) {
    return value.toLocaleString(column?.numberLocale, { maximumSignificantDigits: GENERAL_DIGITS });
  }

  return cellDisplayText(value, format, column?.numberLocale);
}

/** What happened to neighbouring rows or columns, such as "Rows 3–5 removed". */
function lines_text(lines: HistoryDiffLines): string {
  const named = (first: number): string => {
    const label = (at: number) => (lines.axis === "row" ? String(at + 1) : colToA1(at));
    return lines.count === 1 ? label(first) : `${label(first)}–${label(first + lines.count - 1)}`;
  };
  const noun = lines.axis === "row" ? "Row" : "Column";
  const subject = lines.count === 1 ? noun : `${noun}s`;

  switch (lines.change) {
    case "added":
      return `${subject} ${named(lines.first)} added`;
    case "removed":
      return `${subject} ${named(lines.beforeFirst)} removed`;
    case "moved":
      return `${subject} ${named(lines.beforeFirst)} moved to ${named(lines.first)}`;
  }
}

/** How much a page of changes holds, or that there is none. */
function summary_text(page: HistoryDiffPage): string {
  const cells = page.details.length + page.removedDetails.length;
  const settings = page.sheets.length + page.workbook.length;
  if (cells === 0 && page.lines.length === 0 && settings === 0) {
    return "No changes between these versions.";
  }

  const count_of = (axis: HistoryDiffLines["axis"]) =>
    page.lines.reduce((total, lines) => total + (lines.axis === axis ? lines.count : 0), 0);
  const rows = count_of("row");
  const columns = count_of("column");
  const counts = [
    ...(rows > 0 ? [countText(rows, "row")] : []),
    ...(columns > 0 ? [countText(columns, "column")] : []),
    countText(cells, "cell"),
  ];

  return `${counts.join(", ")} changed.${page.logComplete ? "" : " Some older changes don't show who made them."}`;
}

/** The style properties that differ between two versions of a cell, as words. */
function style_change_text(before: Style = {}, after: Style = {}): string {
  const changed = [
    ...changed_keys(before, after).filter((key) => key !== "font" && key !== "alignment"),
    ...changed_keys(before.font, after.font),
    ...changed_keys(before.alignment, after.alignment),
  ];
  return changed.length === 0
    ? "Format changed"
    : `Format changed: ${fieldList(changed, STYLE_FIELD_WORDS)}`;
}

function changed_keys(before: object = {}, after: object = {}): string[] {
  const keys = new Set([...Object.keys(before), ...Object.keys(after)]);
  return [...keys].filter(
    (key) => JSON.stringify(Reflect.get(before, key)) !== JSON.stringify(Reflect.get(after, key)),
  );
}

/** All DOM and requests of one open history panel; no state survives its close. */
class HistoryPanel {
  private readonly lifetime = new AbortController();
  private request: AbortController | undefined;
  private preview: Grid | undefined;
  private comparison: AbortController | undefined;
  private versions: HistoryVersion[] = [];
  private list_cursor: string | undefined;
  private selected: HistoryVersion | undefined;
  private readonly status = panelStatus();
  private readonly list = h("div");
  private readonly detail = h("div");
  private readonly name = panelTextInput();
  private readonly name_form = h("form");
  private readonly pending = panelNote();
  private readonly more: HTMLButtonElement;
  private readonly sync: SyncCoordinator | undefined;
  private readonly dispose_sync: (() => void) | undefined;
  private readonly author: (id: string) => string;

  constructor(
    private readonly grid: Grid,
    private readonly options: HistoryAddonOptions,
    private readonly body: HTMLElement,
    save: boolean,
  ) {
    this.sync = options.sync?.(grid);
    this.author = options.authorName ?? String;
    this.list.className = "sheetwrite-panel-list";
    this.list.setAttribute("role", "group");
    this.list.setAttribute("aria-label", "Saved versions");
    this.detail.className = "sheetwrite-panel-form";
    this.name.maxLength = 256;
    this.name.required = true;
    const name_field = panelField("Version name", this.name, "version-name");
    this.name_form.className = "sheetwrite-panel-form";
    this.name_form.append(
      name_field.element,
      panelActions(
        this.button("Save Version", () => this.save(), true),
        this.button("Cancel", async () => {
          this.name_form.hidden = true;
        }),
      ),
    );
    this.name_form.addEventListener(
      "submit",
      (event) => {
        event.preventDefault();
        void this.run(() => this.save());
      },
      { signal: this.lifetime.signal },
    );
    this.name_form.hidden = !save;
    this.more = this.button("More versions", () => this.load_versions(false));
    const create = this.button("Save a version…", async () => {
      this.name_form.hidden = false;
      this.name.focus();
    });
    const versions = panelSection("Versions");
    versions.append(this.pending, panelActions(create), this.name_form, this.list, this.more);
    body.append(this.status, versions, this.detail);
    this.dispose_sync = this.sync?.on(() => this.show_pending());
    this.show_pending();
    void this.run(async () => {
      await this.load_versions(true);
      if (save) this.name.focus();
    });
  }

  close(): void {
    this.lifetime.abort();
    this.request?.abort();
    this.comparison?.abort();
    this.preview?.destroy();
    this.dispose_sync?.();
    this.options.archive.releaseMemory?.();
  }

  /** A button whose action runs through {@link run}, so its failure shows in the status line. */
  private button(label: string, action: () => Promise<void>, primary = false): HTMLButtonElement {
    return panelButton(label, () => void this.run(action), undefined, primary);
  }

  private async run(action: () => Promise<void>): Promise<void> {
    try {
      await action();
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      if (!this.lifetime.signal.aborted) {
        this.status.textContent = error instanceof Error ? error.message : String(error);
      }
    }
  }

  private show_pending(): void {
    if (!this.sync) {
      this.pending.textContent = "Versions are kept in this browser.";
      return;
    }
    const { connection } = this.sync.state;
    const pending = this.sync.pendingCount;
    const changes = pending === 1 ? "1 change" : `${pending} changes`;
    const online = connection !== "offline" && connection !== "destroyed";

    if (pending === 0) {
      if (connection === "error") {
        this.pending.textContent =
          "Your changes are saved. Changes from other people are not arriving.";
      } else {
        this.pending.textContent = online
          ? "Connected. All changes are saved."
          : "Offline. All changes are saved.";
      }
    } else {
      this.pending.textContent = online
        ? `Saving ${changes}. New versions include them once they are saved.`
        : `Offline: ${changes} waiting to sync.`;
    }
  }

  private async save(): Promise<void> {
    const name = this.name.value.trim();
    if (!name) {
      this.name.reportValidity();
      return;
    }
    this.status.textContent = "Saving your latest changes…";
    const result = await this.sync?.flush();
    this.lifetime.signal.throwIfAborted();
    if (result?.status === "waiting") {
      throw new Error(
        "The version was not saved because some changes have not synced yet. Try again once they are saved.",
      );
    }
    await this.options.archive.saveVersion(
      name,
      this.options.authorId,
      Date.now(),
      this.lifetime.signal,
    );
    this.name.value = "";
    this.name_form.hidden = true;
    await this.load_versions(true);
    this.status.textContent = `Saved “${name}”.`;
  }

  private async load_versions(reset: boolean): Promise<void> {
    const page = await this.options.archive.listVersions({
      maxEntries: PAGE_SIZE,
      ...(reset || !this.list_cursor ? {} : { cursor: this.list_cursor }),
      signal: this.lifetime.signal,
    });
    this.lifetime.signal.throwIfAborted();
    if (reset) {
      this.versions = [];
      this.list.replaceChildren();
    }
    this.versions.push(...page.versions);
    this.list_cursor = page.cursor;
    this.more.hidden = !page.cursor;
    for (const version of page.versions) {
      const button = this.button("", () => this.select(version));
      button.className = "sheetwrite-panel-card sheetwrite-card";
      button.dataset.version = version.id;
      button.setAttribute("aria-pressed", String(version.id === this.selected?.id));
      button.append(
        h("strong", "sheetwrite-panel-card-title", version.name ?? UNNAMED),
        panelMeta(`${this.author(version.authorId)} · ${WHEN.format(version.time)}`),
      );
      this.list.append(button);
    }
    if (this.versions.length === 0) {
      this.status.textContent =
        "No versions yet. Save a version to keep a copy of the workbook as it is now.";
    }
  }

  private async select(version: HistoryVersion): Promise<void> {
    this.request?.abort();
    this.request = new AbortController();
    this.preview?.destroy();
    this.preview = undefined;
    this.selected = version;
    for (const button of this.list.querySelectorAll<HTMLButtonElement>("button[data-version]")) {
      button.setAttribute("aria-pressed", String(button.dataset.version === version.id));
    }
    this.detail.replaceChildren();
    const signal = AbortSignal.any([this.lifetime.signal, this.request.signal]);
    const sheets = await this.historical_sheets(version, signal);
    signal.throwIfAborted();

    const overview = panelSection(version.name ?? UNNAMED);
    overview.append(
      panelNote(`${this.author(version.authorId)} · ${WHEN.format(version.time)}`),
      panelActions(this.button("Preview (read-only)", () => this.show_preview(version, overview))),
    );
    const restore = panelSection("Restore");
    restore.append(this.restore_form(version, sheets));

    const later = this.versions.filter(
      (candidate) => candidate.revision >= version.revision && candidate.id !== version.id,
    );
    const choices: Array<readonly [string, string]> = [
      ["head", "Current workbook"],
      ...later.map(
        (candidate) =>
          [candidate.id, candidate.name ?? `${UNNAMED}, ${WHEN.format(candidate.time)}`] as const,
      ),
    ];
    const target = dropdown(choices, "head");
    const field = panelField("Compare with", target, "compare-version");
    const changes = h("div", "sheetwrite-panel-form");
    target.addEventListener(
      "change",
      () => void this.run(() => this.show_diff(version, target.value, changes)),
      { signal: this.lifetime.signal },
    );
    const compare = h(
      "section",
      "sheetwrite-panel-section",
      h(
        "div",
        "sheetwrite-history-compare",
        h("h3", "sheetwrite-panel-heading sheetwrite-heading", "Changes"),
        field.element,
      ),
      changes,
    );
    this.detail.append(overview, restore, compare);
    await this.show_diff(version, target.value, changes);
  }

  /** Keep only sheet geometry after replay; no historical cells stay in the panel. */
  private async historical_sheets(
    version: HistoryVersion,
    signal: AbortSignal,
  ): Promise<RangeTextSheet[]> {
    const snapshot = await this.options.archive.readVersion(version.id, signal);
    return snapshot.sheets.map(({ id, name, rowCount: row_count, columns }) => ({
      id,
      name,
      rowCount: row_count,
      columns: { length: columns.length },
    }));
  }

  private async show_preview(version: HistoryVersion, section: HTMLElement): Promise<void> {
    const signal = AbortSignal.any([
      this.lifetime.signal,
      this.request?.signal ?? this.lifetime.signal,
    ]);
    this.status.textContent = "Opening the preview…";
    const snapshot = await this.options.archive.readVersion(version.id, signal);
    signal.throwIfAborted();
    this.preview?.destroy();
    section.querySelector(".sheetwrite-panel-preview")?.remove();
    const host = h("div", {
      class: "sheetwrite-panel-preview",
      "aria-label": "Read-only version preview",
    });
    section.append(host);
    this.preview = gridFromSnapshot(host, snapshot, {
      readOnly: true,
      config: { toolbar: false },
    });
    this.status.textContent = "This preview is read-only. Your workbook has not changed.";
  }

  private async show_diff(
    from: HistoryVersion,
    to: string,
    host: HTMLElement,
    cursor?: HistoryDiffCursor,
  ): Promise<void> {
    this.comparison?.abort();
    this.comparison = new AbortController();
    const signal = AbortSignal.any([
      this.lifetime.signal,
      this.request?.signal ?? this.lifetime.signal,
      this.comparison.signal,
    ]);
    this.status.textContent = "Comparing versions…";
    const page = await this.options.archive.diffVersions({
      from: from.id,
      to,
      maxEntries: PAGE_SIZE,
      signal,
      ...(cursor ? { cursor } : {}),
    });
    signal.throwIfAborted();

    host.replaceChildren(this.render_diff(page));
    if (page.cursor) {
      host.append(
        panelActions(
          this.button("Next changes", () => this.show_diff(from, to, host, page.cursor)),
        ),
      );
    }
    this.status.textContent = summary_text(page);
  }

  private render_diff(page: HistoryDiffPage): HTMLUListElement {
    const list = panelList("Changes");
    for (const sheet of page.sheets) {
      const item = panelCard(`Sheet “${sheet.name}”`);
      item.dataset.change = sheet.change;
      item.append(
        panelMeta(
          sheet.change === "changed"
            ? `Changed: ${fieldList(sheet.fields, SHEET_FIELD_WORDS)}`
            : SHEET_CHANGE[sheet.change],
        ),
      );
      list.append(item);
    }
    if (page.workbook.length) {
      const item = panelCard("Workbook settings");
      item.dataset.change = "changed";
      item.append(panelMeta(`Changed: ${fieldList(page.workbook, WORKBOOK_FIELD_WORDS)}`));
      list.append(item);
    }

    // Names and columns of the later version where the diff reports them, else the live ones.
    const live = this.grid.store.getWorkbook().sheets;
    const names = new Map(live.map((sheet) => [sheet.id, sheet.name]));
    for (const sheet of page.sheets) names.set(sheet.sheet, sheet.name);
    const author_text = (index: number | undefined, known: string): string => {
      const author = page.authors[index ?? HISTORY_DIFF_NONE];
      return author ? `${known} ${this.author(author)}` : "Author not known";
    };

    for (const lines of page.lines.slice(0, PAGE_SIZE)) {
      const item = panelCard(`${names.get(lines.sheet) ?? lines.sheet}: ${lines_text(lines)}`);
      item.dataset.change = lines.change;
      item.append(panelMeta(author_text(lines.author, "By")));
      list.append(item);
    }
    if (page.lines.length > PAGE_SIZE) {
      const rest = countText(page.lines.length - PAGE_SIZE, "more change");
      list.append(panelCard(`${rest} of rows and columns`));
    }
    for (let at = 0; at < page.cells.flags.length; at++) {
      const flags = page.cells.flags[at] ?? 0;
      const kind =
        (flags & HistoryDiffFlag.added) !== 0
          ? "added"
          : (flags & HistoryDiffFlag.removed) !== 0
            ? "removed"
            : "changed";
      const sheet = page.sheetIds[page.cells.sheet[at] ?? 0] ?? "";
      const row = page.cells.row[at] ?? 0;
      const col = page.cells.col[at] ?? 0;
      const column = live.find((candidate) => candidate.id === sheet)?.columns[col];
      const detail = page.details[at];

      const item = panelCard(
        `${CELL_CHANGE[kind]}: ${names.get(sheet) ?? sheet}!${colToA1(col)}${row + 1}`,
      );
      item.dataset.change = kind;
      if (detail) {
        item.append(
          h(
            "div",
            null,
            `${cell_text(detail.before, column)} → ${cell_text(detail.after, column)}`,
          ),
        );
      }
      if ((flags & HistoryDiffFlag.style) !== 0) {
        item.append(panelMeta(style_change_text(detail?.before?.style, detail?.after.style)));
      }
      item.append(panelMeta(author_text(page.cells.author[at], "Last changed by")));
      if (detail && detail.writers.length > 1) {
        const writers = detail.writers.map((index) => this.author(page.authors[index] ?? ""));
        item.append(panelMeta(`Edited by ${writers.join(", ")}`));
      }
      list.append(item);
    }

    const { removedCells: removed } = page;
    for (const [at, { before }] of page.removedDetails.entries()) {
      const sheet = page.sheetIds[removed.sheet[at] ?? 0] ?? "";
      const place = `${colToA1(removed.col[at] ?? 0)}${(removed.row[at] ?? 0) + 1}`;
      const item = panelCard(`${CELL_CHANGE.removed}: ${names.get(sheet) ?? sheet}!${place}`);
      item.dataset.change = "removed";
      item.append(
        h("div", null, `${cell_text(before, undefined)} → Row or column removed`),
        panelMeta(author_text(removed.author[at], "Removed by")),
      );
      list.append(item);
    }

    return list;
  }

  private restore_form(version: HistoryVersion, sheets: readonly RangeTextSheet[]): HTMLElement {
    const form = h("div", "sheetwrite-panel-form");
    const scope = dropdown(
      [
        ["workbook", "Whole workbook"],
        ["sheet", "One sheet"],
        ["range", "A range"],
      ],
      "workbook",
    );
    const field = panelField("What to restore", scope, "restore-scope");
    const active =
      sheets.find((item) => item.id === this.grid.getActiveSheet())?.id ?? sheets[0]?.id ?? "";
    const sheet = dropdown(
      sheets.map((item) => [item.id, item.name]),
      active,
    );
    const sheet_field = panelField("Sheet", sheet, "restore-sheet");
    const range = panelTextInput();
    range.placeholder = "A1:B10";
    const range_field = panelField("Range", range, "restore-range");
    const selection = this.grid.getSelection();
    if (selection?.kind === "range") {
      const { start, end } = selection.range;
      range.value = `${colToA1(start.col)}${start.row + 1}:${colToA1(end.col)}${end.row + 1}`;
    } else if (selection?.kind === "cell") {
      range.value = `${colToA1(selection.addr.col)}${selection.addr.row + 1}`;
    }
    const note = panelNote();
    const update = (): void => {
      sheet_field.element.hidden = scope.value === "workbook";
      range_field.element.hidden = scope.value !== "range";
      note.textContent =
        scope.value === "range"
          ? "Restores the values, formulas, formatting, notes, merged cells and links in this range. Everything outside the range stays as it is now."
          : `Restores the size and contents of ${scope.value === "sheet" ? "the sheet" : "every sheet"}. Formulas that point to rows or columns the restore removes show #REF! until you undo. Parts of an Excel file that Sheetwrite can't edit stay as they are now.`;
    };
    scope.addEventListener("change", update, { signal: this.lifetime.signal });
    update();
    const confirm = h("div");
    const restore = this.button(
      "Restore…",
      async () => {
        let target: HistoryRestoreScope;
        if (scope.value === "range") {
          const parsed = parseRangeText(range.value, sheets, sheet.value);
          if ("error" in parsed) throw new Error(parsed.error);
          target = { kind: "range", range: parsed.range };
        } else {
          target =
            scope.value === "sheet" ? { kind: "sheet", sheet: sheet.value } : { kind: "workbook" };
        }
        this.confirm_restore(version, target, sheets, confirm);
      },
      true,
    );
    form.append(
      field.element,
      sheet_field.element,
      range_field.element,
      note,
      panelActions(restore),
      confirm,
    );
    return form;
  }

  private confirm_restore(
    version: HistoryVersion,
    scope: HistoryRestoreScope,
    sheets: readonly RangeTextSheet[],
    host: HTMLElement,
  ): void {
    host.replaceChildren();
    const dialog = h("div", {
      class: "sheetwrite-panel-confirm",
      role: "alertdialog",
      "aria-label": "Confirm version restore",
    });
    const what =
      scope.kind === "workbook"
        ? "the whole workbook"
        : scope.kind === "sheet"
          ? `sheet “${sheets.find((item) => item.id === scope.sheet)?.name ?? scope.sheet}”`
          : `range ${formatRangeText(scope.range, sheets, "")}`;
    const message = h(
      "p",
      null,
      `Restore ${what} from “${version.name ?? UNNAMED}”? You can undo it in one step. In a shared workbook, everyone sees the restore.`,
    );
    const cancel = this.button("Cancel", async () => {
      host.replaceChildren();
    });
    const accept = this.button(
      "Confirm restore",
      async () => {
        const outcome = await this.options.archive.restoreVersion(this.grid, version.id, scope, {
          ...(this.sync ? { sync: this.sync } : {}),
          signal: this.lifetime.signal,
        });
        const error = rejectionMessage(outcome);
        if (error) throw new Error(error);
        host.replaceChildren();
        this.status.textContent = "Restored. Undo puts the workbook back as it was.";
        await this.sync?.flush();
        if (this.sync?.state.activity === "conflict") {
          this.status.textContent =
            "Someone else changed the workbook at the same time. Reload the workbook, then restore the version again.";
        }
      },
      true,
    );
    dialog.append(message, panelActions(accept, cancel));
    host.append(dialog);
    cancel.focus();
  }
}

/** Build the lazy Review › Version History panel for one live grid. */
export function historyPanel(grid: Grid, options: HistoryAddonOptions, save = false): GridPanel {
  return {
    title: "Version History",
    render(body) {
      const panel = new HistoryPanel(grid, options, body, save);
      return () => panel.close();
    },
    trimMemory: () => options.archive.releaseMemory?.(),
  };
}
