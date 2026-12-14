/**
 * The comparison sheet: two libraries' times for the same interactions. Each
 * interaction is a pair of bars on one scale, each library's median with its
 * lowest to highest round; under them, every round as a table, where each
 * row gives each library's median, its lowest and highest round, and a strip
 * with one tick per round, so the reader sees how steady the runs were.
 * Nothing here divides one library's time by the other's: there is no ratio
 * and no verdict.
 *
 * Like `renderPerfBars`, it returns static HTML. The size, metric and machine
 * choices are radio inputs that CSS reads, so the sheet needs no script.
 */
import { type ComparisonStyle, renderComparisonRows } from "./comparison-rows.js";
import { MACHINE_ICONS } from "./machine-compare.js";
import {
  escapeHtml,
  formatSize,
  formatTime,
  type PerfIconMarkup,
  type PerfMachine,
} from "./perf-bars.js";

/** What a panel measures: the interaction's time, or the renderer's heap after it. */
export type SheetMetric = "speed" | "memory";

/** A library the sheet compares; the first one is Sheetwrite. */
export interface SheetLibrary {
  readonly key: string;
  /** "Sheetwrite 0.8.0". */
  readonly name: string;
}

export interface SheetRow {
  /** The benchmark's own name, shown as a tooltip. */
  readonly id: string;
  /** "Down 50 px from the top". */
  readonly label: string;
  /** One of the sheet's `kinds`. */
  readonly kind: string;
  /** Each library's value in every round that completed; an empty list when none did. */
  readonly rounds: Readonly<Record<string, readonly number[]>>;
}

export interface SheetPanel {
  readonly size: number;
  readonly metric: SheetMetric;
  readonly rows: readonly SheetRow[];
}

export interface SheetMachine {
  readonly machine: PerfMachine;
  /** "Linux". */
  readonly name: string;
  /** "x86-64 · Intel Core i9-12900H". */
  readonly detail: string;
  /** "Chromium 153.0 · 10 rounds · Captured 2026-11-28 17:15 UTC · commit 1a2b3c4". */
  readonly note: string;
  /** The rounds the capture ran, so a row can say how many completed. */
  readonly rounds: number;
  readonly panels: readonly SheetPanel[];
}

export interface ComparisonSheet {
  /** Prefix of every input ID; unique on its page. */
  readonly id: string;
  /** How the chart draws the two libraries; see `renderComparisonRows`. */
  readonly style: ComparisonStyle;
  readonly libraries: readonly SheetLibrary[];
  /** Row groups, in reading order: "Scroll", "Edit", … */
  readonly kinds: readonly string[];
  /** Workbook sizes in rows, in tab order. */
  readonly sizes: readonly number[];
  /** The size shown first. */
  readonly defaultSize: number;
  readonly machines: readonly SheetMachine[];
}

/** The round strip runs from this share under the median to this share over it. */
const STRIP_SPREAD = 0.2;
const PERCENT = 100;
const MILLION = 1_000_000;
const THOUSAND = 1_000;

const METRIC_NAMES: Readonly<Record<SheetMetric, string>> = {
  speed: "Time",
  memory: "Memory",
};

/** What the median column holds, per metric. */
const METRIC_HEADERS: Readonly<Record<SheetMetric, string>> = {
  speed: "Median time",
  memory: "Median heap after the step",
};

function format_value(value: number, metric: SheetMetric): string {
  return metric === "speed" ? formatTime(value) : formatSize(value);
}

/** "1k", "100k", "1M": a workbook size in rows, short enough for a tab. */
function size_label(rows: number): string {
  return rows >= MILLION ? `${rows / MILLION}M` : `${rows / THOUSAND}k`;
}

function median_of(values: readonly number[]): number {
  const sorted = [...values].sort((left, right) => left - right);
  const middle = Math.floor(sorted.length / 2);
  const upper = sorted[middle] ?? 0;
  return sorted.length % 2 === 1 ? upper : ((sorted[middle - 1] ?? upper) + upper) / 2;
}

/** A round's place on the strip, from 0 (a fifth under the median) to 100 (a fifth over it). */
function strip_position(value: number, median: number): number {
  if (median <= 0) return PERCENT / 2;
  const offset = (value / median - 1) / STRIP_SPREAD;
  return Math.min(PERCENT, Math.max(0, ((offset + 1) / 2) * PERCENT));
}

/** One tick per round on a strip centred on the median; a round past either end sits on it. */
function round_strip(values: readonly number[], median: number): string {
  const ticks = values
    .map((value) => {
      const at = strip_position(value, median);
      const is_outside = at === 0 || at === PERCENT;
      return `<i style="left:${at.toFixed(2)}%"${is_outside ? " data-outside" : ""}></i>`;
    })
    .join("");
  return `<span class="cmp-sheet__strip" aria-hidden="true">${ticks}</span>`;
}

/** "0.19–0.24 ms": the range names its unit once when both ends share it. */
function round_range(low: number, high: number, metric: SheetMetric): string {
  const low_text = format_value(low, metric);
  const high_text = format_value(high, metric);
  const unit = /\s\S+$/u.exec(high_text)?.[0];
  return unit !== undefined && low_text.endsWith(unit)
    ? `${low_text.slice(0, -unit.length)}–${high_text}`
    : `${low_text} – ${high_text}`;
}

function library_cell(
  library: SheetLibrary,
  values: readonly number[],
  metric: SheetMetric,
  rounds: number,
): string {
  // The name shows only where the table lays out as cards, on narrow screens.
  const name = `<span class="cmp-sheet__library">${escapeHtml(library.name)}</span>`;
  if (values.length === 0) {
    return `<td class="cmp-sheet__cell" data-missing>${name}<span class="cmp-sheet__missing">Did not complete</span></td>`;
  }
  const median = median_of(values);
  const completed =
    values.length === rounds
      ? ""
      : `<small class="cmp-sheet__completed">${values.length} of ${rounds} rounds completed</small>`;
  return `<td class="cmp-sheet__cell">${name}<b class="cmp-sheet__median">${format_value(median, metric)}</b>${round_strip(values, median)}<span class="cmp-sheet__range">${round_range(Math.min(...values), Math.max(...values), metric)}</span>${completed}</td>`;
}

/** Every interaction as bars side by side: each library's median and its lowest to highest round, on one scale. */
function panel_chart(sheet: ComparisonSheet, machine: SheetMachine, panel: SheetPanel): string {
  const [measured, base] = sheet.libraries;
  if (measured === undefined || base === undefined) {
    throw new Error(`${sheet.id}: the sheet compares two libraries`);
  }
  const stat_of = (values: readonly number[]) =>
    values.length === 0
      ? undefined
      : { value: median_of(values), low: Math.min(...values), high: Math.max(...values) };
  const rows = renderComparisonRows({
    style: sheet.style,
    unit: panel.metric === "speed" ? "ms" : "bytes",
    measuredName: measured.name,
    baseName: base.name,
    groups: sheet.kinds.map((kind) => ({
      kind,
      rows: panel.rows
        .filter((row) => row.kind === kind)
        .map((row) => {
          const measured_stat = stat_of(row.rounds[measured.key] ?? []);
          const base_stat = stat_of(row.rounds[base.key] ?? []);
          return {
            id: row.id,
            label: row.label,
            ...(measured_stat === undefined ? {} : { measured: measured_stat }),
            ...(base_stat === undefined ? {} : { base: base_stat }),
          };
        }),
    })),
  });
  return `<div class="cmp-sheet__chart"><p class="cmp-sheet__title">${METRIC_HEADERS[panel.metric]} at ${size_label(panel.size)} rows</p><p class="cmp-sheet__machine"><b>${escapeHtml(machine.name)}</b><span>${escapeHtml(machine.detail)}</span><span>${escapeHtml(machine.note)}</span></p>${rows}</div>`;
}

function panel_markup(sheet: ComparisonSheet, machine: SheetMachine, panel: SheetPanel): string {
  const caption = `${METRIC_HEADERS[panel.metric]} at ${size_label(panel.size)} rows, ${machine.name}`;
  const head = `<thead><tr><th scope="col">Interaction</th>${sheet.libraries
    .map(
      (library) =>
        `<th scope="col"><span class="cmp-sheet__library-head">${escapeHtml(library.name)}</span><span class="cmp-sheet__column-note">${METRIC_HEADERS[panel.metric]}, every round</span></th>`,
    )
    .join("")}</tr></thead>`;
  const bodies = sheet.kinds
    .map((kind) => {
      const rows = panel.rows.filter((row) => row.kind === kind);
      if (rows.length === 0) return "";
      const body_rows = rows.map(
        (row) =>
          `<tr><th scope="row" title="${escapeHtml(row.id)}">${escapeHtml(row.label)}</th>${sheet.libraries
            .map((library) =>
              library_cell(library, row.rounds[library.key] ?? [], panel.metric, machine.rounds),
            )
            .join("")}</tr>`,
      );
      return `<tbody><tr class="cmp-sheet__kind"><th scope="rowgroup" colspan="${sheet.libraries.length + 1}">${escapeHtml(kind)}</th></tr>${body_rows.join("")}</tbody>`;
    })
    .join("");
  return `<section class="cmp-sheet__panel" data-machine="${machine.machine}" data-size="${panel.size}" data-metric="${panel.metric}">${panel_chart(sheet, machine, panel)}<details class="cmp-sheet__rounds"><summary>Every round, as a table</summary>${LEGEND}<div class="cmp-sheet__frame" tabindex="0" role="region" aria-label="${escapeHtml(caption)}"><table class="cmp-sheet__table"><caption class="sw-visually-hidden">${escapeHtml(caption)}</caption>${head}${bodies}</table></div></details></section>`;
}

/** Which choice a radio group makes; CSS shows the panels that match every checked choice. */
type ChoiceKind = "size" | "metric" | "machine";

/** A named segmented radio group in the site's switch style. */
function choice_group(
  sheet_id: string,
  kind: ChoiceKind,
  label: string,
  choices: ReadonlyArray<{
    readonly value: string;
    readonly text: string;
    readonly glyph?: string;
  }>,
  checked: string,
): string {
  const name = `${sheet_id}-${kind}`;
  return `<div class="cmp-sheet__choice"><span class="cmp-sheet__choice-label" id="${name}-label">${escapeHtml(label)}</span><div class="machine-switch" role="radiogroup" aria-labelledby="${name}-label">${choices
    .map(
      (choice) =>
        `<input type="radio" name="${name}" id="${name}-${choice.value}" value="${choice.value}" data-choice="${kind}"${choice.value === checked ? " checked" : ""}><label for="${name}-${choice.value}">${choice.glyph ?? ""}${escapeHtml(choice.text)}</label>`,
    )
    .join("")}</div></div>`;
}

/** How to read a strip, with a sample strip of four steady rounds. */
const LEGEND = `<p class="cmp-sheet__legend"><span class="cmp-sheet__strip cmp-sheet__strip--key" aria-hidden="true"><i style="left:38%"></i><i style="left:47%"></i><i style="left:52%"></i><i style="left:61%"></i></span><span>Each tick is one round. The strip runs from 20% under the median to 20% over it, so a tight group means steady runs; a hollow tick on an end is a round beyond that.</span></p>`;

/** The sheet as HTML: size, metric and machine choices over one table per combination. */
export function renderComparisonSheet(sheet: ComparisonSheet, icon: PerfIconMarkup): string {
  const first_machine = sheet.machines[0];
  if (first_machine === undefined) throw new Error(`${sheet.id}: the sheet has no machine`);
  const metrics = [
    ...new Set(sheet.machines.flatMap((machine) => machine.panels.map((panel) => panel.metric))),
  ];
  const controls = [
    choice_group(
      sheet.id,
      "size",
      "Rows",
      sheet.sizes.map((size) => ({ value: String(size), text: size_label(size) })),
      String(sheet.defaultSize),
    ),
    metrics.length > 1
      ? choice_group(
          sheet.id,
          "metric",
          "Measure",
          metrics.map((metric) => ({ value: metric, text: METRIC_NAMES[metric] })),
          "speed",
        )
      : "",
    sheet.machines.length > 1
      ? choice_group(
          sheet.id,
          "machine",
          "Machine",
          sheet.machines.map((machine) => ({
            value: machine.machine,
            text: machine.name,
            glyph: icon(MACHINE_ICONS[machine.machine]),
          })),
          first_machine.machine,
        )
      : "",
  ].join("");
  const panels = sheet.machines
    .flatMap((machine) => machine.panels.map((panel) => panel_markup(sheet, machine, panel)))
    .join("");
  return `<div class="cmp-sheet" data-pagefind-ignore><div class="cmp-sheet__controls">${controls}</div>${panels}</div>`;
}
