import { afterEach, beforeEach, describe, expect, it } from "bun:test";

import { initializeCodeEnhancements } from "../src/lib/code-enhancements.js";
import {
  installRecordingResizeObserver,
  RecordingResizeObserver,
} from "./resize-observer-recorder.js";

/** Mutation observers report in a microtask after the DOM change. */
async function flush_mutations(): Promise<void> {
  await Promise.resolve();
}

/** A block with a linked name and one without a page, and their explanations in the page's store. */
function mount_code_block() {
  const page = document.createElement("article");
  page.innerHTML = `
    <div class="expressive-code"><pre><code><div class="ec-line"><div class="code"><a class="sw-code-name" href="/docs/api/core/grid/" data-sw-explains="grid" aria-description="Grid" aria-expanded="false" tabindex="0">grid</a>.<span class="sw-code-name" role="button" data-sw-explains="undo" aria-description="→ boolean" aria-expanded="false" tabindex="-1">undo</span>()</div></div><div class="ec-line"><div class="code">done()</div></div></code></pre></div>
    <template class="sw-code-explanations"><div class="sw-code-explanation" id="grid">The grid. <a href="/docs/api/core/grid/">Reference</a></div><div class="sw-code-explanation" id="undo">Undoes the last change.</div></template>`;
  document.body.append(page);
  const [grid, undo] = page.querySelectorAll<HTMLElement>(".sw-code-name");
  if (grid === undefined || undo === undefined) throw new Error("The block has two names");
  return { page, grid, undo };
}

/** The explanations open in the page. */
function open_texts(): (string | undefined)[] {
  return [...document.querySelectorAll(".sw-code-explanation")].map((open) =>
    open.textContent?.trim(),
  );
}

function press_key(target: Element, key: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

/** Clicks and returns whether the browser would still follow the link. */
function click(target: Element, init: MouseEventInit = {}): boolean {
  return target.dispatchEvent(
    new MouseEvent("click", { bubbles: true, cancelable: true, ...init }),
  );
}

let uninstall: () => void = () => {};

beforeEach(() => {
  document.body.replaceChildren();
});

afterEach(() => {
  uninstall();
  uninstall = () => {};
  document.body.replaceChildren();
});

describe("code enhancements", () => {
  it("a click opens the explanation under the name's line, one at a time, and the same name closes it", () => {
    const { grid, undo } = mount_code_block();
    uninstall = initializeCodeEnhancements();

    expect(click(grid)).toBe(false);
    expect(open_texts()).toEqual(["The grid. Reference"]);
    expect(grid.closest(".ec-line")?.nextElementSibling?.id).toBe("grid");
    expect(grid.getAttribute("aria-expanded")).toBe("true");

    click(undo);
    expect(open_texts()).toEqual(["Undoes the last change."]);
    expect(grid.getAttribute("aria-expanded")).toBe("false");

    click(undo);
    expect(open_texts()).toEqual([]);
  });

  it("a click with a modifier key follows the link and opens nothing", () => {
    const { grid } = mount_code_block();
    uninstall = initializeCodeEnhancements();
    expect(click(grid, { metaKey: true })).toBe(true);
    expect(open_texts()).toEqual([]);
  });

  it("Enter opens a name without a page; Escape closes and gives the focus back; so does a click elsewhere", () => {
    const { page, grid, undo } = mount_code_block();
    uninstall = initializeCodeEnhancements();
    press_key(undo, "Enter");
    expect(open_texts()).toEqual(["Undoes the last change."]);

    click(grid);
    page.querySelector<HTMLElement>(".sw-code-explanation a")?.focus();
    press_key(document.activeElement ?? page, "Escape");
    expect(open_texts()).toEqual([]);
    expect(document.activeElement === grid).toBe(true);

    click(grid);
    click(page);
    expect(open_texts()).toEqual([]);
  });

  it("stops observing a code block that a route removes", async () => {
    const restore_resize_observer = installRecordingResizeObserver();
    try {
      uninstall = initializeCodeEnhancements();
      const { page } = mount_code_block();
      await flush_mutations();
      expect(RecordingResizeObserver.observed.size).toBe(1);
      page.remove();
      await flush_mutations();
      expect(RecordingResizeObserver.observed.size).toBe(0);
    } finally {
      uninstall();
      uninstall = () => {};
      restore_resize_observer();
    }
  });

  it("moves the block's one Tab stop with the arrow keys", () => {
    const page = document.createElement("article");
    page.innerHTML = `
      <div class="expressive-code"><pre><code><span class="sw-code-name" tabindex="0">grid</span>.<span class="sw-code-name" tabindex="-1">undo</span>(<a class="sw-code-ref" href="/docs/api/core/grid/" tabindex="-1">Grid</a>)</code></pre></div>`;
    document.body.append(page);
    const [first, second, third] = page.querySelectorAll<HTMLElement>(
      ".sw-code-name, .sw-code-ref",
    );
    if (first === undefined || second === undefined || third === undefined) {
      throw new Error("The block has three symbols");
    }
    uninstall = initializeCodeEnhancements();
    first.focus();

    press_key(first, "ArrowRight");
    expect(document.activeElement === second).toBe(true);
    expect([first.tabIndex, second.tabIndex, third.tabIndex]).toEqual([-1, 0, -1]);

    press_key(second, "End");
    expect(document.activeElement === third).toBe(true);
    expect([first.tabIndex, second.tabIndex, third.tabIndex]).toEqual([-1, -1, 0]);
  });
});
