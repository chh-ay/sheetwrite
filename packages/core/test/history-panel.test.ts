import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { HistoryArchive, historyAddon, MemoryHistoryStorage } from "../src/history-archive.js";
import {
  type CommittedTransaction,
  type DocumentOp,
  type Grid,
  initSheetwrite,
  MemoryPersistenceAdapter,
  type WorkbookSnapshot,
} from "../src/index.js";
import { gridFromSnapshot } from "../src/persistence.js";
import { SyncCoordinator } from "../src/sync-entry.js";
import { installCanvasTestStubs } from "../src/testing.js";

const DOCUMENT = "book";

beforeAll(async () => {
  await initSheetwrite({ addons: [historyAddon()] });
});

let restore_stubs: () => void;
beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});
afterEach(() => {
  restore_stubs();
  document.body.replaceChildren();
});

function snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: 2,
    documentId: DOCUMENT,
    version: 0,
    workbook: { activeSheet: "data" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 3,
        columns: [{ key: "a", header: "A", width: 100 }],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 1,
            colCount: 1,
            cells: [{ rowOffset: 0, colOffset: 0, value: { kind: "literal", value: 1 } }],
          },
        ],
      },
    ],
  };
}

async function setup() {
  const adapter = new MemoryPersistenceAdapter(snapshot());
  const archive = await HistoryArchive.open({
    documentId: DOCUMENT,
    storage: new MemoryHistoryStorage(),
  });
  await archive.initialize(snapshot(), 0);
  adapter.recordHistory(DOCUMENT, {
    record: (commit: CommittedTransaction, capture: () => WorkbookSnapshot) =>
      archive.record(commit, capture),
  });

  const host = document.createElement("div");
  document.body.append(host);
  let sync: SyncCoordinator | undefined;
  const grid = gridFromSnapshot(host, snapshot(), {
    config: { ribbon: true },
    addons: {
      history: {
        archive,
        authorId: "alice",
        authorName: (id: string) => (id === "alice" ? "Alice" : id),
        sync: () => {
          if (!sync) throw new Error("sync is not ready");
          return sync;
        },
      },
    },
  });
  sync = new SyncCoordinator(grid, adapter, {
    documentId: DOCUMENT,
    serverVersion: 0,
    authorId: "alice",
  });

  return { archive, grid, host, sync };
}
/** Resolve when `read` sees the panel state; panel loading and archive calls are asynchronous. */
async function until<T>(read: () => T | null | undefined): Promise<T> {
  const value = read();
  if (value) return value;

  return new Promise<T>((resolve) => {
    const observer = new MutationObserver(() => {
      const next = read();
      if (!next) return;
      observer.disconnect();
      resolve(next);
    });
    observer.observe(document.body, { subtree: true, childList: true, characterData: true });
  });
}

function panel(host: HTMLElement): HTMLElement {
  const element = host.querySelector<HTMLElement>(".sheetwrite-panel");
  if (!element) throw new Error("The history panel is not open");
  return element;
}

function button_in(root: ParentNode, text: string): HTMLButtonElement {
  const button = [...root.querySelectorAll<HTMLButtonElement>("button")].find((candidate) =>
    candidate.textContent?.startsWith(text),
  );
  if (!button) throw new Error(`No button "${text}"`);
  return button;
}

async function edit(grid: Grid, sync: SyncCoordinator, operation: DocumentOp): Promise<void> {
  expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied");
  await sync.flush();
}

async function save_version(grid: Grid, host: HTMLElement, version: string): Promise<void> {
  grid.actions.saveVersion();
  const name = await until(() =>
    host.querySelector<HTMLInputElement>('[data-focus-key="version-name"]'),
  );
  name.value = version;
  button_in(panel(host), "Save Version").click();
  await until(() =>
    host.querySelector("button[data-version]")?.textContent?.includes(version) ? true : null,
  );
}

it("names a deleted row and its value when an added row keeps the row count", async () => {
  const { grid, host, sync } = await setup();
  await save_version(grid, host, "Before");
  await edit(grid, sync, { op: "removeRows", sheet: "data", at: 0, count: 1 });
  await edit(grid, sync, { op: "addRows", sheet: "data", at: 2, count: 1 });

  button_in(panel(host), "Before").click();
  const removed_cell = await until(() =>
    [...panel(host).querySelectorAll("li")].find((item) => item.textContent?.includes("Data!A1")),
  );

  expect(removed_cell.dataset.change).toBe("removed");
  expect(removed_cell.textContent).toContain("1 → Row or column removed");
  expect(removed_cell.textContent).toContain("Removed by Alice");
  const text = panel(host).textContent ?? "";
  expect(text).toContain("Data: Row 1 removed");
  expect(text).toContain("Data: Row 3 added");
  expect(text).not.toContain("No changes between these versions");
  sync.destroy();
  grid.destroy();
});

it("saves a named version, shows the edit and its author, and restores it as one undo step", async () => {
  const { grid, host, sync } = await setup();
  expect(grid.getCommandState("versionHistory").disabled).toBe(false);
  const review = await until(() =>
    [...host.querySelectorAll<HTMLElement>(".sheetwrite-ribbon-tab")].find(
      (tab) => tab.textContent === "Review",
    ),
  );
  review.click();
  expect(host.querySelector('[data-command="versionHistory"]')).not.toBeNull();

  await save_version(grid, host, "Before price change");
  await edit(grid, sync, {
    op: "set",
    addr: { sheet: "data", row: 0, col: 0 },
    value: { kind: "literal", value: 45000 },
  });
  await edit(grid, sync, {
    op: "setSheetMeta",
    sheet: "data",
    patch: { frozenCols: 1, tabColor: "#2563EB" },
  });

  button_in(panel(host), "Before price change").click();
  const change = await until(() =>
    [...panel(host).querySelectorAll("li")].find((item) => item.textContent?.includes("Data!A1")),
  );
  expect(change.textContent).toContain("Data!A1");
  expect(change.textContent).toContain("1 → 45,000");
  expect(change.textContent).toContain("Last changed by Alice");
  // Users read what changed in words, never a property name such as frozenCols.
  const lines = [...panel(host).querySelectorAll("li, li *")]
    .filter((element) => element.children.length === 0)
    .map((element) => element.textContent ?? "");
  expect(lines.join("\n")).toContain("frozen columns");
  expect(lines.filter((line) => /\b[a-z]+[A-Z]/.test(line))).toEqual([]);

  button_in(panel(host), "Restore…").click();
  const confirm = await until(() => host.querySelector('[role="alertdialog"]'));
  button_in(confirm, "Confirm restore").click();
  await until(() =>
    grid.store.getCell({ sheet: "data", row: 0, col: 0 }).resolved === 1 ? true : null,
  );

  grid.undo();
  expect(grid.store.getCell({ sheet: "data", row: 0, col: 0 }).resolved).toBe(45000);
  sync.destroy();
  grid.destroy();
});
