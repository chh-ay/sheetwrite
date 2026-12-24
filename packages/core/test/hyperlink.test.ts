import { afterEach, beforeAll, beforeEach, describe, expect, it, mock } from "bun:test";

import {
  MAX_CELL_FONT_SIZE,
  MIN_CELL_FONT_SIZE,
  sanitizeCellStyle,
} from "../src/cell-style-fields.js";
import { ContextMenu } from "../src/context-menu.js";
import { SheetwriteError } from "../src/errors.js";
import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import {
  hyperlinkAt,
  isSafeExternalHyperlink,
  resolveHyperlinkTarget,
  sanitizeCellHyperlink,
} from "../src/hyperlink.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellHyperlink, GridOptions, Workbook } from "../src/types.js";
import { makeWorkbook, mountHost, scrollerOf, sheet } from "./fixtures.js";

function external_link(url = "https://example.com/report?q=1"): CellHyperlink {
  return {
    id: "link-external",
    ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } }],
    target: { kind: "external", url },
    display: "Open report",
  };
}

let restore_canvas: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_canvas = installCanvasTestStubs();
});

const grids: GridImpl[] = [];

const restore_after: (() => void)[] = [];

afterEach(() => {
  for (const restore of restore_after.splice(0)) restore();
  for (const grid of grids.splice(0)) grid.destroy();
  restore_canvas();
  document.body.replaceChildren();
});

function mount_grid(options: GridOptions & { workbook: Workbook }) {
  const store = new SheetwriteStore(options.workbook);
  const host = mountHost();
  const grid = new GridImpl(host, options, store);
  grids.push(grid);
  return { grid, store, host };
}

/** Replace `window.open` until the test ends; returns the recorder. */
function mock_window_open() {
  const open = mock((..._args: unknown[]) => null);
  const original = window.open;
  window.open = open;
  restore_after.push(() => {
    window.open = original;
  });
  return open;
}

describe("hyperlink policy", () => {
  it("admits only bounded absolute HTTP, HTTPS and mailto targets", () => {
    expect(isSafeExternalHyperlink("https://example.com/path#section")).toBe(true);
    expect(isSafeExternalHyperlink("http://example.com/path?q=1")).toBe(true);
    expect(isSafeExternalHyperlink("mailto:owner@example.com?subject=Sheet")).toBe(true);
    expect(isSafeExternalHyperlink("HTTPS://example.com/path")).toBe(true);
    expect(isSafeExternalHyperlink("HTTP://example.com/path")).toBe(true);
    for (const unsafe of [
      "javascript:alert(1)",
      "vbscript:msgbox(1)",
      "data:text/html,boom",
      "file:///etc/passwd",
      "ftp://example.com/file",
      "https:example.com",
      "http:example.com",
      "http:/example.com",
      " https://example.com",
      "https://user:secret@example.com",
      "http://user@example.com",
      "http://example.com/%0d%0aSet-Cookie:x",
      "not a URL",
      "mailto:owner@example.com?subject=x%0d%0aBcc:attacker@example.com",
    ]) {
      expect(isSafeExternalHyperlink(unsafe)).toBe(false);
    }
  });

  it("sanitizes cell styles without invoking accessors or cloning hostile graphs", () => {
    expect(
      sanitizeCellStyle({
        color: "#123456",
        bold: true,
        fontSize: 16,
        border: { bottom: { color: "#654321", width: 2, style: "solid" } },
      }),
    ).toEqual({
      color: "#123456",
      bold: true,
      fontSize: 16,
      border: { bottom: { color: "#654321", width: 2, style: "solid" } },
    });
    for (const font_size of [MIN_CELL_FONT_SIZE, MAX_CELL_FONT_SIZE]) {
      expect(sanitizeCellStyle({ fontSize: font_size })).toEqual({ fontSize: font_size });
    }
    for (const font_size of [Number.POSITIVE_INFINITY, 546, 1]) {
      expect(sanitizeCellStyle({ fontSize: font_size })).toBeNull();
    }
    const excel_alignment = {
      align: "centerAcrossSelection",
      verticalAlign: "distributed",
      shrinkToFit: true,
      textRotation: "vertical",
    } as const;
    expect(sanitizeCellStyle(excel_alignment)).toEqual(excel_alignment);
    for (const text_rotation of [91, 1.5, "up"]) {
      expect(sanitizeCellStyle({ textRotation: text_rotation })).toBeNull();
    }
    expect(sanitizeCellStyle({ color: "x".repeat(1_000_000) })).toBeNull();
    expect(sanitizeCellStyle({ unknown: { deep: { graph: new Array(10_000) } } })).toBeNull();

    let getter_calls = 0;
    const getter_style = Object.defineProperty({}, "color", {
      enumerable: true,
      get() {
        getter_calls += 1;
        return "#123456";
      },
    });
    expect(sanitizeCellStyle(getter_style)).toBeNull();
    expect(getter_calls).toBe(0);
    const throwing_proxy = new Proxy(
      {},
      {
        ownKeys() {
          throw new Error("hostile");
        },
      },
    );
    expect(sanitizeCellStyle(throwing_proxy)).toBeNull();
    expect(sanitizeCellHyperlink({ ...external_link(), style: getter_style })).toBeNull();
  });

  it("keeps internal targets on stable sheet IDs across rename and rejects removal", () => {
    const workbook = makeWorkbook(2);
    workbook.sheets.push({
      id: "destination",
      name: "Before",
      rowCount: 2,
      columns: workbook.sheets[0]!.columns.map((column) => ({ ...column })),
    });
    const target = {
      kind: "internal" as const,
      range: {
        sheet: "destination",
        start: { row: 1, col: 1 },
        end: { row: 1, col: 1 },
      },
    };
    workbook.sheets[1]!.name = "After";
    expect(resolveHyperlinkTarget(workbook, target)).toEqual({
      kind: "internal",
      address: { sheet: "destination", row: 1, col: 1 },
    });
    workbook.sheets.splice(1, 1);
    expect(() => resolveHyperlinkTarget(workbook, target)).toThrow(
      expect.objectContaining({ code: "unsafe-hyperlink", operation: "hyperlink-activate" }),
    );
  });

  it("fails closed with a public error for malformed runtime targets and range ends", () => {
    const workbook = makeWorkbook(2);
    expect(() =>
      resolveHyperlinkTarget(workbook, { kind: "internal", range: null } as never),
    ).toThrow(SheetwriteError);
    expect(() =>
      resolveHyperlinkTarget(workbook, {
        kind: "internal",
        range: {
          sheet: "s1",
          start: { row: 0, col: 0 },
          end: { row: workbook.sheets[0]!.rowCount, col: 0 },
        },
      }),
    ).toThrow(SheetwriteError);
  });

  it("paints explicit cell link fonts before defaults while retaining the default link look", () => {
    const workbook = makeWorkbook(2);
    const sheet = workbook.sheets[0];
    if (!sheet) throw new Error("missing sheet");
    const link = external_link();
    sheet.hyperlinks = [link];
    const store = new SheetwriteStore(workbook);
    const visible_style = () => {
      const view = store.getVisibleWindow("s1", { start: 0, end: 1 }, [0]);
      return view.styles[view.styleIds[0] ?? 0];
    };

    expect(visible_style()).toMatchObject({ color: "#0563C1", underline: true });
    store.applyTransaction({
      patches: [
        {
          op: "setRangeStyle",
          range: link.ranges[0]!,
          style: { color: "#123456", underline: false },
        },
      ],
    });
    expect(visible_style()).toMatchObject({ color: "#123456", underline: false });
  });

  it("rejects unsafe mutations before document state changes", () => {
    const workbook = makeWorkbook(2);
    const { grid, store } = mount_grid({ workbook });
    expect(grid.setHyperlink(external_link("javascript:alert(1)")).status).toBe("rejected");
    expect(store.getWorkbook().sheets[0]!.hyperlinks).toBeUndefined();
  });

  it("persists hyperlink operations through history, snapshots, structure, and sheet removal", () => {
    const workbook = makeWorkbook(2);
    workbook.sheets.push({
      id: "destination",
      name: "Destination",
      rowCount: 3,
      columns: workbook.sheets[0]!.columns.map((column) => ({ ...column })),
    });
    const { grid, store } = mount_grid({ workbook });
    const hyperlink: CellHyperlink = {
      id: "internal",
      ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } }],
      target: {
        kind: "internal",
        range: {
          sheet: "destination",
          start: { row: 1, col: 1 },
          end: { row: 1, col: 1 },
        },
      },
    };
    expect(grid.setHyperlink(hyperlink).status).toBe("applied");
    grid.undo();
    expect(store.getWorkbook().sheets[0]!.hyperlinks).toEqual([]);
    grid.redo();
    expect(store.exportSnapshot().sheets[0]!.hyperlinks).toEqual([hyperlink]);

    // The target keeps its address, as in Excel.
    store.applyTransaction({
      patches: [{ op: "addRows", sheet: "destination", at: 0, count: 1 }],
    });
    store.applyTransaction({
      patches: [{ op: "moveRows", sheet: "destination", from: 2, count: 1, to: 0 }],
    });
    store.applyTransaction({
      patches: [
        {
          op: "addColumns",
          sheet: "destination",
          at: 0,
          columns: [{ key: "inserted", header: "Inserted", width: 100 }],
        },
      ],
    });
    store.applyTransaction({
      patches: [{ op: "moveColumns", sheet: "destination", from: 2, count: 1, to: 0 }],
    });
    store.applyTransaction({
      patches: [{ op: "removeRows", sheet: "destination", at: 1, count: 1 }],
    });
    expect(store.getWorkbook().sheets[0]!.hyperlinks).toEqual([hyperlink]);
    const before_removal = store.getWorkbook().sheets[0]!.hyperlinks;
    expect(grid.removeSheet("destination").status).toBe("applied");
    expect(store.getWorkbook().sheets[0]!.hyperlinks![0]!.target).toEqual({ kind: "broken" });
    const reopened = SheetwriteStore.fromSnapshot(store.exportSnapshot());
    expect(reopened.getWorkbook().sheets[0]!.hyperlinks![0]!.target).toEqual({ kind: "broken" });
    grid.undo();
    expect(store.getWorkbook().sheets[0]!.hyperlinks).toEqual(before_removal);
  });

  it("keeps a target whose row is deleted, also when saved, and can't follow it", () => {
    const workbook = makeWorkbook(5);
    const { grid, store } = mount_grid({ workbook });
    const link_to = (row: number): CellHyperlink => ({
      id: "last-row",
      ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } }],
      target: {
        kind: "internal",
        range: { sheet: "s1", start: { row, col: 0 }, end: { row, col: 0 } },
      },
    });
    const links = () => store.getWorkbook().sheets[0]!.hyperlinks;
    expect(grid.setHyperlink(link_to(4)).status).toBe("applied");

    store.applyTransaction({ patches: [{ op: "removeRows", sheet: "s1", at: 2, count: 2 }] });
    const reopened = SheetwriteStore.fromSnapshot(store.exportSnapshot());
    expect(reopened.getWorkbook().sheets[0]!.hyperlinks).toEqual([link_to(4)]);
    expect(() => grid.activateHyperlink({ sheet: "s1", row: 0, col: 0 })).toThrow(
      expect.objectContaining({ code: "unsafe-hyperlink", operation: "hyperlink-activate" }),
    );

    expect(grid.removeHyperlink("last-row").status).toBe("applied");
    expect(links()).toEqual([]);
    grid.undo();
    expect(links()).toEqual([link_to(4)]);

    // No sheet has this row.
    grid.setHyperlink(link_to(1_048_576));
    expect(links()).toEqual([link_to(4)]);
  });

  it("emits a validated host event without opening external URLs", () => {
    const workbook = makeWorkbook(2);
    workbook.sheets[0]!.hyperlinks = [external_link()];
    const { grid } = mount_grid({ workbook, hyperlinkActivation: "event-only" });
    const events: unknown[] = [];
    grid.on("hyperlink-activate", (event) => events.push(event));
    const open = mock_window_open();

    expect(grid.activateHyperlink({ sheet: "s1", row: 0, col: 0 })).toBe(true);
    expect(events).toEqual([
      expect.objectContaining({
        address: { sheet: "s1", row: 0, col: 0 },
        hyperlink: external_link(),
        target: { kind: "external", href: "https://example.com/report?q=1" },
        defaultPrevented: false,
      }),
    ]);
    expect(open).not.toHaveBeenCalled();
  });

  it("revalidates after host mutation and emits nothing for an unsafe target", () => {
    const workbook: Workbook = makeWorkbook(2);
    workbook.sheets[0]!.hyperlinks = [external_link()];
    const { grid } = mount_grid({ workbook });
    let emitted = false;
    grid.on("hyperlink-activate", () => {
      emitted = true;
    });
    workbook.sheets[0]!.hyperlinks![0]!.target = {
      kind: "external",
      url: "javascript:alert(1)",
    };

    expect(grid.activateHyperlink({ sheet: "s1", row: 0, col: 0 })).toBe(false);
    expect(emitted).toBe(false);
  });

  describe("following a link", () => {
    const HREF = "https://example.com/report?q=1";
    const NEW_TAB = [HREF, "_blank", "noopener,noreferrer"];

    function linked_grid(options: Partial<GridOptions> = {}) {
      const workbook = makeWorkbook(4);
      const first = workbook.sheets[0];
      if (first === undefined) throw new Error("expected the fixture's sheet");
      first.hyperlinks = [external_link()];
      return { ...mount_grid({ ...options, workbook }), workbook };
    }

    /** The centre of cell A1 on the scroller, where the grid has no toolbar. */
    function a1_point(workbook: Workbook): { clientX: number; clientY: number } {
      const width = workbook.sheets[0]?.columns[0]?.width;
      if (width === undefined) throw new Error("expected the fixture's first column");
      return {
        clientX: DEFAULT_THEME.rowHeaderWidth + width / 2,
        clientY: DEFAULT_THEME.headerHeight + DEFAULT_THEME.rowHeight / 2,
      };
    }

    function press(
      target: EventTarget,
      type: string,
      init: PointerEventInit & { clientX: number; clientY: number },
      time_stamp = 0,
    ): void {
      const event = new PointerEvent(type, {
        button: 0,
        pointerId: 1,
        bubbles: true,
        cancelable: true,
        ...init,
      });
      Object.defineProperty(event, "timeStamp", { value: time_stamp });
      target.dispatchEvent(event);
    }

    let platform: PropertyDescriptor | undefined;
    beforeEach(() => {
      platform = Object.getOwnPropertyDescriptor(navigator, "platform");
      Object.defineProperty(navigator, "platform", { configurable: true, value: "Win32" });
    });
    afterEach(() => {
      if (platform) Object.defineProperty(navigator, "platform", platform);
      else Reflect.deleteProperty(navigator, "platform");
    });

    it("stores and opens a plain http link in a new tab, as Excel does", () => {
      const { grid } = linked_grid();
      const open = mock_window_open();
      const placed = grid.setHyperlink({
        id: "link-http",
        ranges: [{ sheet: "s1", start: { row: 1, col: 0 }, end: { row: 1, col: 0 } }],
        target: { kind: "external", url: "http://example.com/legacy" },
      });

      expect(placed.status).toBe("applied");
      expect(grid.activateHyperlink({ sheet: "s1", row: 1, col: 0 })).toBe(true);
      expect(open.mock.calls).toEqual([
        ["http://example.com/legacy", "_blank", "noopener,noreferrer"],
      ]);
    });

    it("opens a safe external link in a new tab from the API by default", () => {
      const { grid } = linked_grid();
      const open = mock_window_open();

      expect(grid.activateHyperlink({ sheet: "s1", row: 0, col: 0 })).toBe(true);
      expect(open.mock.calls).toEqual([NEW_TAB]);
    });

    it("leaves the link to a host that prevents the event's default", () => {
      const { grid } = linked_grid();
      const open = mock_window_open();
      grid.on("hyperlink-activate", (event) => event.preventDefault());

      expect(grid.activateHyperlink({ sheet: "s1", row: 0, col: 0 })).toBe(true);
      expect(open).not.toHaveBeenCalled();
    });

    it("goes to an internal link's cells and selects them, as Excel does", () => {
      const workbook = makeWorkbook(4);
      const first = workbook.sheets[0];
      if (first === undefined) throw new Error("expected the fixture's sheet");
      workbook.sheets.push(sheet("s2", 20));
      first.hyperlinks = [
        {
          id: "link-internal",
          ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } }],
          target: {
            kind: "internal",
            range: { sheet: "s2", start: { row: 5, col: 1 }, end: { row: 6, col: 2 } },
          },
        },
      ];
      const { grid } = mount_grid({ workbook });

      expect(grid.activateHyperlink({ sheet: "s1", row: 0, col: 0 })).toBe(true);
      expect(grid.getActiveSheet()).toBe("s2");
      expect(grid.getSelection()).toEqual({
        kind: "range",
        range: { sheet: "s2", start: { row: 5, col: 1 }, end: { row: 6, col: 2 } },
      });
    });

    it("opens the link on Ctrl+click, and on Cmd+click but not Ctrl+click on macOS", () => {
      const { host, workbook } = linked_grid();
      const scroller = scrollerOf(host);
      const open = mock_window_open();

      press(scroller, "pointerdown", { ...a1_point(workbook), ctrlKey: true });
      expect(open.mock.calls).toEqual([NEW_TAB]);

      Object.defineProperty(navigator, "platform", { configurable: true, value: "MacIntel" });
      press(scroller, "pointerdown", { ...a1_point(workbook), ctrlKey: true });
      press(scroller, "pointerup", a1_point(workbook));
      expect(open).toHaveBeenCalledTimes(1);
      press(scroller, "pointerdown", { ...a1_point(workbook), metaKey: true });
      expect(open.mock.calls).toEqual([NEW_TAB, NEW_TAB]);
    });

    it("opens the link on a tap, not on a touch that scrolls", () => {
      const { host, grid, workbook } = linked_grid();
      const scroller = scrollerOf(host);
      const open = mock_window_open();
      const at = a1_point(workbook);
      // A tap on the active cell opens its menu; the link is elsewhere.
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 1 } });

      press(scroller, "pointerdown", { ...at, pointerType: "touch", pointerId: 2 });
      press(document, "pointercancel", { ...at, pointerType: "touch", pointerId: 2 });
      expect(open).not.toHaveBeenCalled();

      // Later than a double tap's window, so this press is a tap of its own.
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 1 } });
      const later = 1000;
      press(scroller, "pointerdown", { ...at, pointerType: "touch", pointerId: 3 }, later);
      press(document, "pointerup", { ...at, pointerType: "touch", pointerId: 3 }, later);
      expect(open.mock.calls).toEqual([NEW_TAB]);
    });

    it("opens the link from Open Hyperlink in the cell menu with Enter", () => {
      const { host, grid } = linked_grid();
      const menu = new ContextMenu(host, {}, DEFAULT_THEME, grid.actions, grid);
      const open = mock_window_open();
      const cell = { sheet: "s1", row: 0, col: 0 };
      grid.setSelection({ kind: "cell", addr: cell });

      try {
        menu.open({ cell, clientX: 10, clientY: 10 });
        const item = host.querySelector<HTMLElement>('[data-context-menu-item="openHyperlink"]');
        if (item === null) throw new Error("expected Open Hyperlink in the cell menu");
        item.focus();
        item.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      } finally {
        menu.destroy();
      }

      expect(open.mock.calls).toEqual([NEW_TAB]);
    });
  });

  it("returns cloned metadata from range lookup", () => {
    const workbook = makeWorkbook(2);
    workbook.sheets[0]!.hyperlinks = [
      {
        ...external_link(),
        ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } }],
      },
    ];
    const found = hyperlinkAt(workbook, { sheet: "s1", row: 1, col: 1 });
    expect(found?.id).toBe("link-external");
    found!.ranges[0]!.end.row = 0;
    expect(workbook.sheets[0]!.hyperlinks![0]!.ranges[0]!.end.row).toBe(1);
  });
});
