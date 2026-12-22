import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { GridConfig } from "../src/types.js";
import { makeWorkbook, mountHost } from "./fixtures.js";

const TOOLBAR_MODULE = "../src/ribbon/command-toolbar.js";
const ITEM_PX = 26;
const GAP_PX = 4;

/**
 * A stand-in for the browser's layout of the toolbar: items of one width in a
 * row beside the More button. It counts layouts as a browser does: a read
 * after a change of what shows costs one. `scale` is the host's transform,
 * which a box is measured with and `clientWidth` is not.
 */
const layout = { width: 0, scale: 1, count: 0, seen: "" };

function toolbar_parts(element: Element) {
  const toolbar = element.closest(".sheetwrite-command-toolbar");
  const row = toolbar?.querySelector(".sheetwrite-command-toolbar-row");
  const more = toolbar?.querySelector<HTMLElement>(".sheetwrite-command-toolbar-more");
  if (!toolbar || !row || !more) return null;

  const items = [...row.children].filter((item) => item instanceof HTMLElement);
  const shows = [...items, more].map((item) => (item.hidden ? "0" : "1")).join("");
  if (shows !== layout.seen) {
    layout.seen = shows;
    layout.count += 1;
  }
  return { toolbar, row, more, items };
}

function row_width(more: HTMLElement): number {
  return layout.width - (more.hidden ? 0 : ITEM_PX + GAP_PX);
}

/**
 * Makes every element measure `name` with `read`. Returns the undo, which
 * puts back what the environment itself had: later test files share it.
 */
function stub_width(
  name: "clientWidth" | "offsetWidth" | "scrollWidth",
  read: (element: HTMLElement) => number,
): () => void {
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, name);
  Object.defineProperty(HTMLElement.prototype, name, {
    configurable: true,
    get(this: HTMLElement) {
      return read(this);
    },
  });

  return () => {
    if (original === undefined) Reflect.deleteProperty(HTMLElement.prototype, name);
    else Object.defineProperty(HTMLElement.prototype, name, original);
  };
}

/** The width the toolbar or its row has inside, in its own pixels. */
function inner_width(element: HTMLElement): number {
  const parts = toolbar_parts(element);
  if (parts?.toolbar === element) return layout.width;
  return parts?.row === element ? row_width(parts.more) : 0;
}

let restore: () => void;
const cleanups: (() => void)[] = [];

beforeAll(async () => {
  await initSheetwrite();
  await import(TOOLBAR_MODULE);
});

beforeEach(() => {
  const restore_stubs = installCanvasTestStubs();
  const measured = HTMLElement.prototype.getBoundingClientRect;

  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    const parts = toolbar_parts(this);
    const { scale } = layout;
    if (parts?.row === this) return new DOMRect(0, 0, row_width(parts.more) * scale, ITEM_PX);

    const index = parts?.items.indexOf(this) ?? -1;
    if (parts === null || index < 0) return measured.call(this);
    if (this.hidden) return new DOMRect(0, 0, 0, 0);

    const before = parts.items.slice(0, index).filter((item) => !item.hidden).length;
    return new DOMRect(before * (ITEM_PX + GAP_PX) * scale, 0, ITEM_PX * scale, ITEM_PX * scale);
  };
  const restore_widths = [
    stub_width("clientWidth", inner_width),
    stub_width("offsetWidth", inner_width),
    stub_width("scrollWidth", (element) => {
      const parts = toolbar_parts(element);
      if (parts?.row !== element) return 0;

      const shown = parts.items.filter((item) => !item.hidden).length;
      return Math.max(row_width(parts.more), shown * (ITEM_PX + GAP_PX) - GAP_PX);
    }),
  ];

  restore = () => {
    HTMLElement.prototype.getBoundingClientRect = measured;
    for (const restore_width of restore_widths) restore_width();
    restore_stubs();
  };
});

afterEach(() => {
  for (const cleanup of cleanups.splice(0).reverse()) cleanup();
  restore();
});

async function next_frame(): Promise<void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  requestAnimationFrame(() => queueMicrotask(resolve));
  await promise;
}

async function mount(config: GridConfig) {
  const workbook = makeWorkbook(3);
  const store = new SheetwriteStore(workbook);
  const host = mountHost();
  const grid = new GridImpl(host, { workbook, config }, store);
  cleanups.push(
    () => store.dispose(),
    () => grid.destroy(),
  );

  await import(TOOLBAR_MODULE);
  await next_frame();
  const toolbar = (): HTMLElement => {
    const element = host.querySelector<HTMLElement>(".sheetwrite-command-toolbar");
    if (element === null) throw new Error("the grid has no toolbar");
    return element;
  };
  return { grid, toolbar };
}

it.each([
  [390, 1],
  [768, 1],
  [1200, 1],
  [900, 0.5],
  [900, 1.6],
])(
  "at %i px, scaled by %d, shows what fits beside More, without a layout for each command it folds",
  async (width, scale) => {
    layout.width = width;
    layout.scale = scale;
    const { grid, toolbar } = await mount({ toolbar: true });

    layout.count = 0;
    grid.setConfig({ toolbar: true, export: true });
    await import(TOOLBAR_MODULE);
    await next_frame();

    const parts = toolbar_parts(toolbar());
    if (parts === null) throw new Error("the toolbar has no row");
    const shown = parts.items.filter((item) => !item.hidden);
    const room = row_width(parts.more);
    const used = shown.length * (ITEM_PX + GAP_PX) - GAP_PX;
    expect(parts.more.hidden).toBe(false);
    expect(used).toBeLessThanOrEqual(room);
    // One more would not fit; a separator left at the end makes that two.
    expect(used + 2 * (ITEM_PX + GAP_PX)).toBeGreaterThan(room);

    // Dozens of commands fold at each width; one layout each was the fault.
    const folded = parts.items.length - shown.length;
    expect(folded).toBeGreaterThan(20);
    expect(layout.count).toBeLessThanOrEqual(6);
  },
);

it("keeps the toolbar when the new config changes nothing it shows", async () => {
  layout.width = 768;
  layout.scale = 1;
  const { grid, toolbar } = await mount({ toolbar: true });
  const built = toolbar();

  // A component writes these inline, so each render brings new objects.
  grid.setConfig({ toolbar: true, contextMenu: [], paste: { keepValidation: true } });
  await next_frame();
  expect(toolbar() === built).toBe(true);

  grid.setConfig({ toolbar: true, bold: false, italic: false });
  await import(TOOLBAR_MODULE);
  await next_frame();
  expect(toolbar() === built).toBe(false);
  expect(toolbar().querySelector('[data-command="bold"]')).toBeNull();
});
