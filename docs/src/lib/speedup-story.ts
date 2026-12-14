/**
 * The speed story for a head-to-head benchmark: headline cards with both
 * libraries' times, every interaction's medians side by side on a time axis,
 * and every number on demand. A Linux | Mac switch picks one machine's panel;
 * times from different machines are never put side by side. Nothing here
 * divides one library's time by the other's: there is no ratio and no verdict.
 * Like `renderPerfBars`, it returns static HTML: the switch and disclosures are
 * form controls and `<details>`, and the value panels show on hover and
 * keyboard focus, so the story needs no script.
 */
import { type ComparisonStyle, renderComparisonRows } from "./comparison-rows.js";
import { machineSwitch } from "./machine-compare.js";
import { escapeHtml, formatTime, type PerfIconMarkup, type PerfMachine } from "./perf-bars.js";

export interface StoryInteraction {
  readonly id: string;
  /** "Scroll down · top left". */
  readonly label: string;
  /** The interaction within its kind, for the numbers table: "Down 50 px from the top". */
  readonly shortLabel: string;
  /** One of `STORY_CATEGORIES`. */
  readonly category: string;
  /** Sheetwrite's median, with the lowest and highest round as `[low, high]`. */
  readonly measured: { readonly value: number; readonly spread: readonly number[] };
  /** The compared library's median; absent when it did not complete. */
  readonly base?: number;
  /** The compared library's lowest and highest round, as `[low, high]`. */
  readonly baseSpread?: readonly number[];
}

export interface StoryMachine {
  readonly machine: PerfMachine;
  /** "Linux". */
  readonly name: string;
  /** "x86-64 · Intel Core i9-12900H". */
  readonly detail: string;
  /** "100,000 rows · median of 10 rounds · Chromium 153 · captured 2026-10-28". */
  readonly note: string;
  readonly interactions: readonly StoryInteraction[];
}

export interface SpeedupStory {
  readonly id: string;
  /** "Handsontable". */
  readonly baseName: string;
  /** How the overview draws the two libraries; see `renderComparisonRows`. */
  readonly style: ComparisonStyle;
  readonly machines: readonly StoryMachine[];
}

/** The kinds of interaction, in reading order. */
export const STORY_CATEGORIES = [
  "Scroll",
  "Edit",
  "Insert/remove rows",
  "Keyboard",
  "Paint",
] as const;

/** The headline cards: the first interaction of each of these kinds, as the benchmark lists them. */
const HEADLINE_CATEGORIES = ["Scroll", "Edit", "Insert/remove rows", "Paint"] as const;

function spread_of(interaction: StoryInteraction): [number, number] {
  const [low = interaction.measured.value, high = interaction.measured.value] =
    interaction.measured.spread;
  return [low, high];
}

function headline_cards(machine: StoryMachine, base_name: string): string {
  const cards = HEADLINE_CATEGORIES.flatMap((category) => {
    const first = machine.interactions.find((interaction) => interaction.category === category);
    if (first === undefined) return [];
    const base =
      first.base === undefined
        ? `${escapeHtml(base_name)} did not complete`
        : `${escapeHtml(base_name)} <b>${formatTime(first.base)}</b>`;
    return [
      `<li class="speed-story__card"><p class="speed-story__kicker">${escapeHtml(category)}</p><p class="speed-story__big"><b>${formatTime(first.measured.value)}</b><span>Sheetwrite</span></p><p class="speed-story__what">${escapeHtml(first.label)}</p><p class="speed-story__vs">${base}</p></li>`,
    ];
  });
  return `<ul class="speed-story__cards">${cards.join("")}</ul>`;
}

/** Every interaction on one line, both libraries' medians on one time scale. */
function overview(machine: StoryMachine, story: SpeedupStory): string {
  return renderComparisonRows({
    style: story.style,
    unit: "ms",
    measuredName: "Sheetwrite",
    baseName: story.baseName,
    groups: STORY_CATEGORIES.map((kind) => ({
      kind,
      rows: machine.interactions
        .filter((interaction) => interaction.category === kind)
        .map((interaction) => {
          const [low, high] = spread_of(interaction);
          const base = interaction.base;
          const [base_low = base, base_high = base] = interaction.baseSpread ?? [];
          return {
            id: interaction.id,
            label: interaction.shortLabel,
            measured: { value: interaction.measured.value, low, high },
            ...(base === undefined || base_low === undefined || base_high === undefined
              ? {}
              : { base: { value: base, low: base_low, high: base_high } }),
          };
        }),
    })),
  });
}

/** A time without its unit: "1.16" from "1.16 ms". */
function without_unit(text: string): string {
  return text.replace(/\s\S+$/u, "");
}

function unit_of(text: string): string {
  return text.slice(without_unit(text).length);
}

/** "1.23 ms (1.16–1.51)": the median, then its lowest and highest round, with the unit once when they share it. */
function time_with_spread(median: number, low: number, high: number): string {
  const [median_text, low_text, high_text] = [median, low, high].map(formatTime) as [
    string,
    string,
    string,
  ];
  const unit = unit_of(median_text);
  const shared = unit_of(low_text) === unit && unit_of(high_text) === unit;
  const spread = shared
    ? `${without_unit(low_text)}–${without_unit(high_text)}`
    : `${low_text}–${high_text}`;
  return `${escapeHtml(median_text)} <small>(${escapeHtml(spread)})</small>`;
}

/**
 * One machine's numbers as a plain table, grouped by kind. The cells carry
 * their column name, so a phone shows each row as a card.
 */
function numbers_table(machine: StoryMachine, base_name: string): string {
  const columns = ["Interaction", "Sheetwrite", base_name];
  const head = columns.map((column) => `<th scope="col">${escapeHtml(column)}</th>`).join("");
  // The value sits in a span so a phone card lays it out beside its column name.
  const cell = (column: string, html: string) =>
    `<td data-label="${escapeHtml(column)}">${html === "" ? "" : `<span>${html}</span>`}</td>`;
  const groups = STORY_CATEGORIES.map((category) => {
    const interactions = machine.interactions.filter(
      (interaction) => interaction.category === category,
    );
    if (interactions.length === 0) return "";
    const rows = interactions.map((interaction) => {
      const [low, high] = spread_of(interaction);
      return `<tr><th scope="row" title="${escapeHtml(interaction.label)}">${escapeHtml(interaction.shortLabel)}</th>${[
        cell("Sheetwrite", time_with_spread(interaction.measured.value, low, high)),
        cell(
          base_name,
          interaction.base === undefined ? "did not complete" : formatTime(interaction.base),
        ),
      ].join("")}</tr>`;
    });
    return `<tbody><tr class="speed-story__kind"><th scope="rowgroup" colspan="${columns.length}">${escapeHtml(category)}</th></tr>${rows.join("")}</tbody>`;
  }).join("");
  const caption = `Every interaction on ${machine.name}`;
  return `<div class="speed-story__table" tabindex="0" role="region" aria-label="${escapeHtml(caption)}"><table class="speed-story__data"><caption>${escapeHtml(caption)}</caption><thead><tr>${head}</tr></thead>${groups}</table></div>`;
}

/** The story as HTML: a machine switch over one panel per machine. */
export function renderSpeedupStory(story: SpeedupStory, icon: PerfIconMarkup): string {
  const panels = story.machines
    .map(
      (machine) =>
        `<section class="speed-story__panel" data-machine="${machine.machine}" aria-label="${escapeHtml(machine.name)} results"><p class="speed-story__meta"><b>${escapeHtml(machine.name)}</b><span>${escapeHtml(machine.detail)}</span><span class="speed-story__note">${escapeHtml(machine.note)}</span></p>${headline_cards(machine, story.baseName)}<div class="speed-story__lanes">${overview(machine, story)}</div><details class="speed-story__details"><summary>Show all numbers</summary>${numbers_table(machine, story.baseName)}</details></section>`,
    )
    .join("");
  const switcher = machineSwitch(
    {
      id: story.id,
      label: `Machine for the comparison with ${story.baseName}`,
      machines: story.machines,
      all: false,
    },
    icon,
  );
  return `<div class="speed-story" data-pagefind-ignore>${switcher}${panels}</div>`;
}
