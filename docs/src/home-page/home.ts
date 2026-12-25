/**
 * Starts the home page. The route renders all of it as text and pictures; what
 * needs no grid works at once, and the grids (live-sheets.ts) come after the
 * page has loaded.
 */
import { showFirstTypes } from "@docs/lib/code-explanations.js";
import { afterLoadWhenIdle, sparesData } from "@docs/lib/deferred-start.js";

import { onTabListKey } from "../components/tabKeys.js";
import { type BarCell, colorsOf, connectBar, onThemeChange, part } from "./page-sheet.js";

/** The formula bar at the top shows and edits the cell that the reader chose last, in whichever scene. */
function connect_formula_bar(): void {
  const name = part(document, "[data-cell-name]");
  const field = part<HTMLInputElement>(document, "[data-cell-input]");
  let active: BarCell | undefined;
  const show = (cell: BarCell): void => {
    active = cell;
    name.textContent = cell.name;
    field.value = cell.input();
  };
  connectBar(show);
  field.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || active === undefined) return;
    const typed = field.value.trim();
    const number = Number(typed);
    active.write(typed !== "" && Number.isFinite(number) ? number : typed);
    show(active);
  });
}

/** The upright lines and those of the letters, painted as a grid paints its own at this zoom. */
function paint_lines(home: HTMLElement): void {
  const scale = devicePixelRatio;
  const rows = part<HTMLElement>(home, ".sw-home-rows");
  const edges = Array.from(
    rows.querySelectorAll<HTMLElement>(".lines i"),
    (each) => each.offsetLeft,
  );
  const color = colorsOf(home)("--line");
  for (const selector of [".lines canvas", ".letters canvas"]) {
    const canvas = part<HTMLCanvasElement>(home, selector);
    canvas.width = Math.max(1, Math.round(rows.clientWidth * scale));
    canvas.height = 1;
    const context = canvas.getContext("2d");
    if (context === null) return;
    context.setTransform(scale, 0, 0, 1, 0, 0);
    context.fillStyle = color;
    for (const x of edges) context.fillRect(x, 0, 1, 1);
  }
  document.documentElement.toggleAttribute("data-lines", true);
}

function keep_lines(home: HTMLElement): void {
  const paint = (): void => paint_lines(home);
  paint();
  window.addEventListener("resize", paint);
  onThemeChange(paint);
}

/** The letters of the columns pass under the canvas, and show again when its picture has passed them. */
function pass_letters(home: HTMLElement): void {
  const canvas = part(home, "#canvas");
  const picture = part(canvas, ".picture");
  const letters = part(home, ".letters");
  const pass = (): void => {
    const has_passed =
      picture.getBoundingClientRect().bottom <= letters.getBoundingClientRect().bottom;
    canvas.toggleAttribute("data-passed", has_passed);
  };
  window.addEventListener("scroll", pass, { passive: true });
  window.addEventListener("resize", pass);
  pass();
}

/** The frameworks are tabs: one shows its code at a time. */
function connect_frameworks(home: HTMLElement): void {
  const tabs = Array.from(home.querySelectorAll<HTMLElement>('.frameworks [role="tab"]'));
  const ids = tabs.map((tab) => tab.id);
  const panel_of = (tab: HTMLElement): HTMLElement =>
    part(home, `#${tab.getAttribute("aria-controls") ?? ""}`);
  const choose = (id: string): void => {
    for (const tab of tabs) {
      const is_chosen = tab.id === id;
      tab.ariaSelected = String(is_chosen);
      tab.tabIndex = is_chosen ? 0 : -1;
      panel_of(tab).hidden = !is_chosen;
    }
  };
  for (const tab of tabs) {
    tab.addEventListener("click", () => choose(tab.id));
    tab.addEventListener("keydown", (event) =>
      onTabListKey(event, ids, tab.id, choose, (id) => id),
    );
  }
}

/** The grids start by themselves, or at the first press or key of a reader who is saving data. */
function start_sheets(home: HTMLElement): void {
  const start = (): void => {
    void import("./live-sheets.js").then(({ startSheets: start_all }) => start_all(home));
  };
  if (!sparesData()) {
    afterLoadWhenIdle(start);
    return;
  }

  const first_use = new AbortController();
  for (const kind of ["pointerdown", "keydown"]) {
    home.addEventListener(
      kind,
      () => {
        first_use.abort();
        start();
      },
      { signal: first_use.signal },
    );
  }
}

export function startHome(home: HTMLElement): void {
  connect_formula_bar();
  connect_frameworks(home);
  showFirstTypes();
  keep_lines(home);
  pass_letters(home);
  start_sheets(home);
}
