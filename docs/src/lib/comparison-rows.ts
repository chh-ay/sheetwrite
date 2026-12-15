/**
 * Comparison rows: one line per interaction, its label, a lane on a scale the
 * whole figure shares, and the times at the end. Two styles draw the two
 * libraries:
 * - `pair`: two thin bars per row, Sheetwrite in the accent and the other
 *   library muted, each ending at its median with a faint whisker from its
 *   lowest to its highest round;
 * - `tick`: one bar for Sheetwrite, the other library's median as a tick on
 *   the same lane, and "0.23 ms vs 39.7 ms" at the end.
 * Nothing here divides one library's time by the other's: there is no ratio
 * and no verdict. Like `renderPerfBars`, it returns static HTML.
 */
import { escapeHtml, formatSize, formatTime } from "./perf-bars.js";

/** A library's median in one row, with its lowest and highest round. */
export interface RowStat {
  readonly value: number;
  readonly low: number;
  readonly high: number;
}

export interface ComparisonRow {
  readonly id: string;
  /** "Down 50 px from the top". */
  readonly label: string;
  /** Sheetwrite's result; absent when no round completed. */
  readonly measured?: RowStat;
  /** The other library's result; absent when no round completed. */
  readonly base?: RowStat;
}

export type ComparisonStyle = "pair" | "tick";

export interface ComparisonRows {
  readonly style: ComparisonStyle;
  /** Times on a log scale in decades; bytes on a linear scale from zero. */
  readonly unit: "ms" | "bytes";
  /** "Sheetwrite 0.8.0". */
  readonly measuredName: string;
  /** "Handsontable 18.1.2". */
  readonly baseName: string;
  /** Row groups in reading order, each under its kind: "Scroll", "Edit", … */
  readonly groups: ReadonlyArray<{
    readonly kind: string;
    readonly rows: readonly ComparisonRow[];
  }>;
}

const PERCENT = 100;
/** A linear byte axis ticks at quarters of its round maximum. */
const LINEAR_STEPS = 4;
const KIB = 1024;
/** A bar never draws shorter than this share of its lane, so a tiny value stays visible. */
const MIN_BAR_PERCENT = 0.5;
/** An axis with more labels than this labels every other one where its lane is narrow. */
const DENSE_TICKS = 4;

interface Scale {
  readonly at: (value: number) => number;
  readonly ticks: ReadonlyArray<{ readonly at: number; readonly label: string }>;
  readonly note: string;
}

/** Decades in milliseconds read in the unit a reader expects: "100 µs", "10 ms", "1 s". */
const MS_PER_SECOND = 1000;
const US_PER_MS = 1000;

function decade_label(exponent: number): string {
  const ms = 10 ** exponent;
  if (ms >= MS_PER_SECOND) return `${(ms / MS_PER_SECOND).toLocaleString("en-US")}\u00a0s`;
  if (ms >= 1) return `${ms.toLocaleString("en-US")}\u00a0ms`;
  return `${(ms * US_PER_MS).toLocaleString("en-US", { maximumFractionDigits: 3 })}\u00a0µs`;
}

function log_scale(values: readonly number[]): Scale {
  const positive = values.filter((value) => value > 0);
  const low = Math.floor(Math.log10(Math.min(...positive)));
  const high = Math.max(low + 1, Math.ceil(Math.log10(Math.max(...positive))));
  const span = high - low;
  return {
    at: (value) =>
      value <= 0 ? 0 : Math.min(PERCENT, ((Math.log10(value) - low) / span) * PERCENT),
    ticks: Array.from({ length: span + 1 }, (_, index) => ({
      at: (index / span) * PERCENT,
      label: decade_label(low + index),
    })),
    note: "Median time, log scale",
  };
}

/** A round step of 1, 2 or 5 times a power of 1,024 bytes' unit, so the ticks read cleanly. */
function linear_scale(values: readonly number[]): Scale {
  const largest = Math.max(...values, 1);
  const unit = KIB ** Math.max(0, Math.floor(Math.log(largest) / Math.log(KIB)));
  const raw_step = largest / unit / LINEAR_STEPS;
  const magnitude = 10 ** Math.floor(Math.log10(raw_step));
  const step =
    ([1, 2, 5, 10].find((factor) => factor * magnitude >= raw_step) ?? 10) * magnitude * unit;
  const top = step * LINEAR_STEPS;
  return {
    at: (value) => Math.min(PERCENT, (value / top) * PERCENT),
    ticks: Array.from({ length: LINEAR_STEPS + 1 }, (_, index) => ({
      at: (index / LINEAR_STEPS) * PERCENT,
      label: index === 0 ? "0" : formatSize(step * index),
    })),
    note: "Median heap after the step",
  };
}

function format_value(value: number, unit: ComparisonRows["unit"]): string {
  return unit === "ms" ? formatTime(value) : formatSize(value);
}

function percent(value: number): string {
  return `${value.toFixed(2)}%`;
}

/** A bar from the lane's start to the median, with a whisker over its lowest to highest round. */
function bar(stat: RowStat, series: "measured" | "base", scale: Scale): string {
  const end = Math.max(MIN_BAR_PERCENT, scale.at(stat.value));
  const low = scale.at(stat.low);
  const high = scale.at(stat.high);
  return `<span class="cmp-rows__bar" data-series="${series}" style="width:${percent(end)}"></span><i class="cmp-rows__whisker" data-series="${series}" style="left:${percent(low)};width:${percent(Math.max(0, high - low))}"></i>`;
}

function row_markup(row: ComparisonRow, input: ComparisonRows, scale: Scale): string {
  const time = (stat: RowStat | undefined) =>
    stat === undefined ? "did not complete" : format_value(stat.value, input.unit);
  const lane =
    input.style === "pair"
      ? `<span class="cmp-rows__track" data-series="measured">${row.measured === undefined ? "" : bar(row.measured, "measured", scale)}</span><span class="cmp-rows__track" data-series="base">${row.base === undefined ? "" : bar(row.base, "base", scale)}</span>`
      : `<span class="cmp-rows__track" data-series="measured">${row.measured === undefined ? "" : bar(row.measured, "measured", scale)}${row.base === undefined ? "" : `<i class="cmp-rows__tick" style="left:${percent(scale.at(row.base.value))}"></i>`}</span>`;
  const value =
    input.style === "pair"
      ? `<b data-series="measured">${time(row.measured)}</b><span data-series="base">${time(row.base)}</span>`
      : `<b data-series="measured">${time(row.measured)}</b> <span data-series="base">vs ${time(row.base)}</span>`;
  // The lane is drawn; the names and times are read from the value column.
  const spoken = `${escapeHtml(input.measuredName)} ${time(row.measured)}, ${escapeHtml(input.baseName)} ${time(row.base)}`;
  return `<li class="cmp-rows__row" title="${escapeHtml(row.id)}"><span class="cmp-rows__label">${escapeHtml(row.label)}</span><span class="cmp-rows__lane" role="img" aria-label="${spoken}">${lane}</span><span class="cmp-rows__value" aria-hidden="true">${value}</span></li>`;
}

/** The rows as HTML: a key, one axis for every row, and the rows under their kinds. */
export function renderComparisonRows(input: ComparisonRows): string {
  const values = input.groups.flatMap((group) =>
    group.rows.flatMap((row) =>
      [row.measured, row.base].flatMap((stat) =>
        stat === undefined ? [] : [stat.low, stat.value, stat.high],
      ),
    ),
  );
  if (values.length === 0) return "";
  const scale = input.unit === "ms" ? log_scale(values) : linear_scale(values);
  const ticks = scale.ticks
    .map((tick) => `<span style="left:${percent(tick.at)}">${escapeHtml(tick.label)}</span>`)
    .join("");
  const key = `<p class="cmp-rows__key"><span data-series="measured"><i></i>${escapeHtml(input.measuredName)}</span><span data-series="base"><i></i>${escapeHtml(input.baseName)}</span><span data-series="whisker"><i></i>Lowest to highest round</span></p>`;
  const groups = input.groups
    .filter((group) => group.rows.length > 0)
    .map(
      (group) =>
        `<li class="cmp-rows__group"><p class="cmp-rows__kind">${escapeHtml(group.kind)}</p><ul>${group.rows.map((row) => row_markup(row, input, scale)).join("")}</ul></li>`,
    )
    .join("");
  return `<figure class="cmp-rows" data-style="${input.style}" style="--cmp-steps:${scale.ticks.length - 1}">${key}<div class="cmp-rows__axis" aria-hidden="true"><span class="cmp-rows__axis-title">${scale.note}</span><span class="cmp-rows__ticks"${scale.ticks.length > DENSE_TICKS ? " data-dense" : ""}>${ticks}</span></div><ul class="cmp-rows__groups">${groups}</ul></figure>`;
}
