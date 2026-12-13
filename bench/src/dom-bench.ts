/**
 * h() against hand-written DOM code, in Bun over happy-dom: a 10-element
 * dialog row and a 200-item menu, each built by h and by the same
 * createElement, property and setAttribute calls written out by hand. A
 * second hand-written run (A/A) measures the noise. A third menu variant
 * clones one built row and fills it, the shape a template() helper would have.
 *
 * Rounds interleave the variants in a rotating order, so drift and GC land on
 * all of them, and each variant is compared with hand-written code in the same
 * round. The A/A band is the middle half of the hand-written runs' paired
 * ratios. The bar: h's median paired ratio is within 5 % of hand-written code.
 *
 * Usage: bun run src/dom-bench.ts [--seconds <n>] (default 1)
 */
import { GlobalRegistrator } from "@happy-dom/global-registrator";

import { h } from "../../packages/core/src/dom.js";

if (typeof document === "undefined") GlobalRegistrator.register();

const MENU_ITEMS = 200;
const BAR = 1.05;
const DEFAULT_SECONDS = 1;
const ROUNDS = 41;
const NS_PER_MS = 1e6;

const seconds_flag = process.argv.indexOf("--seconds");
const seconds =
  seconds_flag === -1 ? DEFAULT_SECONDS : Number(process.argv[seconds_flag + 1] ?? DEFAULT_SECONDS);

function row_by_h(): HTMLElement {
  return h(
    "div",
    { class: "sheetwrite-dialog-row", role: "group", "aria-label": "Minimum" },
    h("label", { class: "sheetwrite-dialog-label", htmlFor: "minimum" }, "Minimum:"),
    h(
      "select",
      { class: "sheetwrite-select", id: "minimum-kind" },
      h("option", { value: "number" }, "Number"),
      h("option", { value: "percent" }, "Percent"),
    ),
    h("input", {
      class: "sheetwrite-dialog-control sheetwrite-input",
      id: "minimum",
      type: "text",
      maxLength: 255,
      value: "0",
    }),
    h(
      "button",
      {
        type: "button",
        class: "sheetwrite-icon-button",
        title: "Collapse",
        "aria-label": "Collapse",
      },
      h("span", { class: "sheetwrite-icon", "data-icon": "collapse", "aria-hidden": "true" }),
    ),
    h("span", { class: "sheetwrite-swatch", style: { "--sheetwrite-swatch": "#c00000" } }),
    h("p", { class: "sheetwrite-dialog-error", role: "alert", hidden: true }),
  );
}

function row_by_hand(): HTMLElement {
  const row = document.createElement("div");
  row.className = "sheetwrite-dialog-row";
  row.setAttribute("role", "group");
  row.setAttribute("aria-label", "Minimum");

  const label = document.createElement("label");
  label.className = "sheetwrite-dialog-label";
  label.htmlFor = "minimum";
  label.textContent = "Minimum:";

  const select = document.createElement("select");
  select.className = "sheetwrite-select";
  select.id = "minimum-kind";
  const number = document.createElement("option");
  number.value = "number";
  number.textContent = "Number";
  const percent = document.createElement("option");
  percent.value = "percent";
  percent.textContent = "Percent";
  select.append(number, percent);

  const input = document.createElement("input");
  input.className = "sheetwrite-dialog-control sheetwrite-input";
  input.id = "minimum";
  input.type = "text";
  input.maxLength = 255;
  input.value = "0";

  const button = document.createElement("button");
  button.type = "button";
  button.className = "sheetwrite-icon-button";
  button.title = "Collapse";
  button.setAttribute("aria-label", "Collapse");
  const icon = document.createElement("span");
  icon.className = "sheetwrite-icon";
  icon.setAttribute("data-icon", "collapse");
  icon.setAttribute("aria-hidden", "true");
  button.append(icon);

  const swatch = document.createElement("span");
  swatch.className = "sheetwrite-swatch";
  swatch.style.setProperty("--sheetwrite-swatch", "#c00000");

  const error = document.createElement("p");
  error.className = "sheetwrite-dialog-error";
  error.setAttribute("role", "alert");
  error.hidden = true;

  row.append(label, select, input, button, swatch, error);
  return row;
}

const LABELS = Array.from({ length: MENU_ITEMS }, (_, index) => `Command ${index + 1}`);

function menu_by_h(): HTMLElement {
  const menu = h("div", { class: "sheetwrite-menu", role: "menu" });
  for (const [index, label] of LABELS.entries())
    menu.appendChild(
      h(
        "button",
        {
          type: "button",
          class: "sheetwrite-row",
          role: "menuitem",
          tabIndex: -1,
          "data-command": String(index),
        },
        h("span", { class: "sheetwrite-icon-slot", "aria-hidden": "true" }),
        h("span", "sheetwrite-label", label),
        h("span", "sheetwrite-shortcut", "Ctrl+K"),
      ),
    );
  return menu;
}

function menu_by_hand(): HTMLElement {
  const menu = document.createElement("div");
  menu.className = "sheetwrite-menu";
  menu.setAttribute("role", "menu");
  for (const [index, label] of LABELS.entries()) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "sheetwrite-row";
    row.setAttribute("role", "menuitem");
    row.tabIndex = -1;
    row.setAttribute("data-command", String(index));
    const slot = document.createElement("span");
    slot.className = "sheetwrite-icon-slot";
    slot.setAttribute("aria-hidden", "true");
    const text = document.createElement("span");
    text.className = "sheetwrite-label";
    text.textContent = label;
    const shortcut = document.createElement("span");
    shortcut.className = "sheetwrite-shortcut";
    shortcut.textContent = "Ctrl+K";
    row.append(slot, text, shortcut);
    menu.appendChild(row);
  }
  return menu;
}

/** One built row, cloned per item with its label and command filled in. */
function menu_by_clone(): HTMLElement {
  const menu = h("div", { class: "sheetwrite-menu", role: "menu" });
  const model = h(
    "button",
    { type: "button", class: "sheetwrite-row", role: "menuitem", tabIndex: -1 },
    h("span", { class: "sheetwrite-icon-slot", "aria-hidden": "true" }),
    h("span", "sheetwrite-label"),
    h("span", "sheetwrite-shortcut", "Ctrl+K"),
  );
  for (const [index, label] of LABELS.entries()) {
    const row = model.cloneNode(true) as HTMLButtonElement;
    row.setAttribute("data-command", String(index));
    const text = row.children[1];
    if (text !== undefined) text.textContent = label;
    menu.appendChild(row);
  }
  return menu;
}

interface Variant {
  readonly name: string;
  readonly build: () => HTMLElement;
  readonly samples: number[];
}

interface Workload {
  readonly name: string;
  readonly variants: readonly Variant[];
}

const variant = (name: string, build: () => HTMLElement): Variant => ({
  name,
  build,
  samples: [],
});

const WORKLOADS: readonly Workload[] = [
  {
    name: "dialog row (10 elements)",
    variants: [
      variant("hand", row_by_hand),
      variant("hand A/A", row_by_hand),
      variant("h", row_by_h),
    ],
  },
  {
    name: `menu (${MENU_ITEMS} items)`,
    variants: [
      variant("hand", menu_by_hand),
      variant("hand A/A", menu_by_hand),
      variant("h", menu_by_h),
      variant("clone", menu_by_clone),
    ],
  },
];

/** Builds per sample, so each sample of one variant takes about `target_ms`. */
function calibrate(build: () => HTMLElement, target_ms: number): number {
  let builds = 1;
  for (;;) {
    const start = Bun.nanoseconds();
    for (let index = 0; index < builds; index++) build();
    const elapsed_ms = (Bun.nanoseconds() - start) / NS_PER_MS;
    if (elapsed_ms >= target_ms / 4)
      return Math.max(1, Math.round((builds * target_ms) / elapsed_ms));
    builds *= 2;
  }
}

function median(values: readonly number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = sorted.length >> 1;
  return sorted.length % 2 === 1
    ? (sorted[middle] ?? 0)
    : ((sorted[middle - 1] ?? 0) + (sorted[middle] ?? 0)) / 2;
}

/** The ratio of `name`'s sample to hand-written code's, round by round. */
function paired_ratios(workload: Workload, name: string): number[] {
  const by_name = (wanted: string): readonly number[] => {
    const found = workload.variants.find((candidate) => candidate.name === wanted);
    if (found === undefined) throw new Error(`no ${wanted} variant in ${workload.name}`);
    return found.samples;
  };
  const hand = by_name("hand");
  return by_name(name).map((sample, round) => sample / (hand[round] ?? sample));
}

function quantile(values: readonly number[], at: number): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.round((sorted.length - 1) * at)] ?? 0;
}

const variant_count = WORKLOADS.reduce((sum, workload) => sum + workload.variants.length, 0);
const target_ms = (seconds * 1000) / (ROUNDS * variant_count);
let passed = true;

for (const workload of WORKLOADS) {
  const first = workload.variants[0];
  if (first === undefined) continue;
  for (const candidate of workload.variants) candidate.build();
  const builds = calibrate(first.build, target_ms);

  for (let round = 0; round < ROUNDS; round++)
    for (let offset = 0; offset < workload.variants.length; offset++) {
      const candidate = workload.variants[(round + offset) % workload.variants.length];
      if (candidate === undefined) continue;
      // Each sample starts on a collected heap, so a collection the previous
      // variant's garbage triggers does not land on this one.
      Bun.gc(true);
      const start = Bun.nanoseconds();
      for (let index = 0; index < builds; index++) candidate.build();
      candidate.samples.push((Bun.nanoseconds() - start) / builds);
    }

  const aa = paired_ratios(workload, "hand A/A");
  const ratio = median(paired_ratios(workload, "h"));
  passed &&= ratio <= BAR;
  console.log(`${workload.name}: ${builds} builds per sample, ${ROUNDS} rounds`);
  for (const candidate of workload.variants) {
    const time = median(candidate.samples);
    const paired = median(paired_ratios(workload, candidate.name));
    console.log(
      `  ${candidate.name.padEnd(9)} ${(time / 1000).toFixed(2).padStart(9)} µs  ${paired.toFixed(3)}× hand`,
    );
  }
  const band = (value: number): string => `${((value - 1) * 100).toFixed(1)} %`;
  console.log(
    `  A/A band ${band(quantile(aa, 0.25))} to ${band(quantile(aa, 0.75))}, h ${band(ratio)}`,
  );
}

console.log(passed ? "h is within 5 % of hand-written code" : "h is more than 5 % slower");
process.exitCode = passed ? 0 : 1;
