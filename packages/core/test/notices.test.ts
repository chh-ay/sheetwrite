import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import { type Grid, initSheetwrite } from "../src/index.js";
import { createSpreadsheetShell, type SpreadsheetShell } from "../src/shell.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { makeColumnarData, makeWorkbook } from "./fixtures.js";

/** Longer than the delay before progress shows. */
const PAST_PROGRESS_DELAY_MS = 450;
/** Longer than the time progress stays once shown. */
const PAST_PROGRESS_MIN_MS = 650;
const FRAME_MS = 16;

/** Moves the faked clock: the progress delay and minimum time are timers. */
const advance = (milliseconds: number) => vi.advanceTimersByTime(milliseconds);
const next_frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

let restore_canvas: () => void;
let grid: Grid | undefined;
let shell: SpreadsheetShell | undefined;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_canvas = installCanvasTestStubs();
});

afterEach(() => {
  shell?.destroy();
  grid?.destroy();
  shell = undefined;
  grid = undefined;
  document.body.replaceChildren();
  restore_canvas();
});

function mount(): { grid: Grid; host: HTMLElement } {
  const host = document.createElement("div");
  document.body.append(host);
  grid = buildGrid(host, { workbook: makeWorkbook(10), data: makeColumnarData(10) });
  return { grid, host };
}

const cards = (host: ParentNode) => [...host.querySelectorAll<HTMLElement>(".sheetwrite-notice")];
const live = (host: ParentNode, role: "status" | "alert") =>
  host.querySelector<HTMLElement>(`.sheetwrite-notices-live[role="${role}"]`)?.textContent;

describe("notices", () => {
  it("shows a notice without taking the focus and reads it once, a warning at once", async () => {
    const { grid, host } = mount();
    host.focus();
    grid.notify({ message: "Pasted 120 cells.", kind: "success" });
    grid.notify({ message: "3 cells were not pasted.", kind: "warning" });
    await next_frame();

    expect(cards(host).map((card) => card.dataset.kind)).toEqual(["success", "warning"]);
    expect(document.activeElement).toBe(host);
    expect(live(host, "status")).toBe("Pasted 120 cells.");
    expect(live(host, "alert")).toBe("3 cells were not pasted.");
  });

  it("runs an action, dismisses its notice and gives the keyboard back to the grid", () => {
    const { grid, host } = mount();
    let undone = 0;
    grid.notify({ message: "Pasted.", action: { label: "Undo", run: () => (undone += 1) } });
    const button = host.querySelector<HTMLElement>(".sheetwrite-notice-action");
    button?.focus();
    button?.click();

    expect(undone).toBe(1);
    expect(cards(host)).toHaveLength(0);
    expect(document.activeElement).toBe(host);
  });

  it("clears a notice when its time runs out, keeps one with duration 0, and Escape dismisses it", () => {
    const { grid, host } = mount();
    grid.notify({ message: "Saved." });
    grid.notify({ message: "Stays.", duration: 0 });
    const [timed, kept] = cards(host);
    timed?.querySelector(".sheetwrite-notice-timer")?.dispatchEvent(new Event("animationend"));

    expect(cards(host)).toEqual(kept ? [kept] : []);
    expect(kept?.querySelector(".sheetwrite-notice-timer")).toBeNull();
    kept
      ?.querySelector(".sheetwrite-notice-close")
      ?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(cards(host)).toHaveLength(0);
    expect(host.querySelector(".sheetwrite-notices")?.hasAttribute("hidden")).toBe(true);
  });

  it("shows at most three notices; an older one waits and shows again when one goes", async () => {
    const { grid, host } = mount();
    const notices = ["one", "two", "three", "four"].map((message) => grid.notify({ message }));

    expect(cards(host).map((card) => card.textContent)).toEqual(["two", "three", "four"]);
    notices[3]?.dismiss();
    expect(cards(host).map((card) => card.textContent)).toEqual(["one", "two", "three"]);
  });
});

describe("progress", () => {
  async function mount_shell(): Promise<HTMLElement> {
    const host = document.createElement("div");
    document.body.append(host);
    shell = await createSpreadsheetShell(host, {
      grid: { workbook: makeWorkbook(10), data: makeColumnarData(10) },
    });
    return host;
  }

  const bar = (host: ParentNode) => host.querySelector<HTMLElement>(".sheetwrite-progress");
  /** The next frame on the faked clock, which fakes `requestAnimationFrame` too. */
  const next_faked_frame = async (): Promise<void> => {
    const frame = next_frame();
    advance(FRAME_MS);
    await frame;
  };

  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows nothing for fast work", async () => {
    const host = await mount_shell();
    shell?.grid.progress({ message: "Calculating" }).done();
    advance(PAST_PROGRESS_DELAY_MS);

    expect(bar(host)).toBeNull();
    expect(live(host, "status")).toBe("");
  });

  it("shows long work in the status bar, reads it at its start and end, then hands over its outcome", async () => {
    const host = await mount_shell();
    const task = shell?.grid.progress({ message: "Importing Sales.xlsx", value: 0.2 });
    advance(PAST_PROGRESS_DELAY_MS);
    await next_faked_frame();

    const shown = bar(host);
    expect(shown?.closest(".sheetwrite-shell-bottom-row")).not.toBeNull();
    expect(shown?.getAttribute("role")).toBe("progressbar");
    expect(shown?.getAttribute("aria-valuenow")).toBe("20");
    expect(live(host, "status")).toBe("Importing Sales.xlsx");

    task?.update({ value: 0.45 });
    expect(shown?.getAttribute("aria-valuenow")).toBe("45");
    expect(shown?.textContent).toBe("Importing Sales.xlsx: 45%");
    // A share does not chatter: the live region keeps the start.
    expect(live(host, "status")).toBe("Importing Sales.xlsx");

    task?.done({ message: "Imported Sales.xlsx.", kind: "success" });
    expect(cards(host).map((card) => card.textContent)).toEqual(["Imported Sales.xlsx."]);
    advance(PAST_PROGRESS_MIN_MS);
    await next_faked_frame();
    expect(bar(host)).toBeNull();
    expect(live(host, "status")).toBe("Importing Sales.xlsx: done");
  });

  it("shows work without a known share as indeterminate, with its count", async () => {
    const host = await mount_shell();
    shell?.grid.progress({ message: "Waiting on results", count: 12 });
    advance(PAST_PROGRESS_DELAY_MS);

    expect(bar(host)?.hasAttribute("data-indeterminate")).toBe(true);
    expect(bar(host)?.hasAttribute("aria-valuenow")).toBe(false);
    expect(bar(host)?.textContent).toBe("Waiting on results · 12 left");
  });
});

describe("progress pill", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows a grid without a status bar its work in a pill, with Cancel for cancelable work", () => {
    const { grid, host } = mount();
    let cancelled = 0;
    const task = grid.progress({ message: "Importing Sales.xlsx", cancel: () => (cancelled += 1) });
    advance(PAST_PROGRESS_DELAY_MS);

    const pill = host.querySelector<HTMLElement>(".sheetwrite-progress-pill");
    expect(pill?.hasAttribute("data-indeterminate")).toBe(true);
    expect(pill?.querySelector(".sheetwrite-progress-label")?.textContent).toBe(
      "Importing Sales.xlsx",
    );
    pill?.querySelector<HTMLElement>(".sheetwrite-progress-cancel")?.click();
    expect(cancelled).toBe(1);

    task.update({ value: 0.45, cancel: undefined });
    expect(pill?.querySelector('[role="progressbar"]')?.getAttribute("aria-valuenow")).toBe("45");
    expect(pill?.querySelector<HTMLElement>(".sheetwrite-progress-cancel")?.hidden).toBe(true);
  });
});

describe("F6 in the shell", () => {
  it("reaches the notices between the sheet and the sheet tabs", async () => {
    const host = document.createElement("div");
    document.body.append(host);
    shell = await createSpreadsheetShell(host, {
      grid: { workbook: makeWorkbook(10), data: makeColumnarData(10) },
    });
    const grid_host = host.querySelector<HTMLElement>(".sheetwrite-shell-grid");
    shell.grid.notify({ message: "Pasted.", action: { label: "Undo", run: () => {} } });
    grid_host?.focus();
    grid_host?.dispatchEvent(new KeyboardEvent("keydown", { key: "F6", bubbles: true }));

    expect(document.activeElement?.closest(".sheetwrite-notices")).not.toBeNull();
  });
});
