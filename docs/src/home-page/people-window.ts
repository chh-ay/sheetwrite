import {
  type CellAddress,
  type CellScalar,
  createGrid,
  type DocumentOp,
  type Grid,
  type Theme,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { SyncCoordinator } from "@sheetwrite/core/sync";

import {
  type ShowcaseCollaborationServer,
  ShowcaseNetworkLink,
} from "../showcases/collaboration-protocol.js";
import { followInBar, QUIET, standAt } from "./page-sheet.js";
import {
  type CellEdit,
  contentOf,
  DOCUMENT,
  FIRST_VERSION,
  type PersonKey,
  SHEET,
} from "./people-plan.js";

export interface PersonOptions {
  readonly key: PersonKey;
  readonly host: HTMLElement;
  readonly server: ShowcaseCollaborationServer;
  readonly first: WorkbookSnapshot;
  readonly top: number;
  /** The cell that is chosen at the start. */
  readonly start: CellAddress;
  columnWidth(): number;
  theme(): Partial<Theme>;
  isConnected(): boolean;
  /** The connection or what waits for it has changed. */
  onState(): void;
  /** This person wrote into a cell; `shown` is what it shows now. */
  onOwnEdit(edit: CellEdit, shown: CellScalar): void;
  /** The sheet's cells have changed, or the grid is a new one. */
  onChange(grid: Grid): void;
}

interface OpenDocument {
  readonly grid: Grid;
  readonly sync: SyncCoordinator;
}

/** One person's window: a grid, its connection, and the coordinator that keeps both in step. */
export class Person {
  readonly link: ShowcaseNetworkLink;
  private shown: OpenDocument | undefined;
  private next_mutation = 1;
  private is_joining = false;

  private constructor(private readonly options: PersonOptions) {
    this.link = new ShowcaseNetworkLink(options.server);
  }

  static async open(options: PersonOptions): Promise<Person> {
    const person = new Person(options);
    await person.show(options.first, options.start);
    return person;
  }

  private get opened(): OpenDocument {
    if (this.shown === undefined) throw new Error("This person's window has no grid yet");
    return this.shown;
  }

  get grid(): Grid {
    return this.opened.grid;
  }

  get sync(): SyncCoordinator {
    return this.opened.sync;
  }

  /** Sends what waits. A change that cannot leave now stays pending and goes with the next send. */
  async send(): Promise<void> {
    try {
      await this.sync.flush();
    } catch (error) {
      // The pulled plug and a reloaded plan both stop a send on purpose.
      const is_stopped = error instanceof DOMException && error.name === "AbortError";
      if (!is_stopped && this.options.isConnected()) {
        console.error("A change did not reach the server", error);
      }
    }
  }

  /** The columns fill this person's own window; nobody else gets those widths. */
  fitColumns(): void {
    const { grid } = this;
    const width = this.options.columnWidth();
    const columns = grid.store.getWorkbook().sheets[0]?.columns ?? [];
    const operations = columns.flatMap((column, col): DocumentOp[] =>
      column.width === width ? [] : [{ op: "setColumn", sheet: SHEET, col, patch: { width } }],
    );
    if (operations.length > 0) grid.applyRemoteOperations(operations);
    this.followTheme();
  }

  followTheme(): void {
    this.grid.replaceTheme(this.options.theme());
  }

  private async show(document_now: WorkbookSnapshot, chosen: CellAddress): Promise<void> {
    const { key, host, top } = this.options;
    const snapshot = structuredClone(document_now);
    const width = this.options.columnWidth();
    for (const sheet of snapshot.sheets) {
      sheet.columns = sheet.columns.map((column) => ({ ...column, width }));
    }
    const grid = await createGrid(host, {
      snapshot,
      theme: this.options.theme(),
      config: QUIET,
    });
    const version = document_now.version ?? FIRST_VERSION;
    this.link.startFrom(version);
    standAt(host, top);
    const sync = new SyncCoordinator(grid, this.link, {
      documentId: DOCUMENT,
      serverVersion: version,
      createMutationId: () => `${key}-${this.next_mutation++}`,
    });
    this.shown = { grid, sync };
    this.connect(this.shown, chosen);
  }

  private connect({ grid, sync }: OpenDocument, chosen: CellAddress): void {
    const { host, top } = this.options;
    sync.on((event) => {
      this.options.onState();
      if (event.type === "pending" && this.options.isConnected()) void this.send();
      if (event.type === "conflict") void this.join();
    });
    sync.subscribe(this.link);
    followInBar(grid, host);
    grid.setSelection({ kind: "cell", addr: chosen });
    grid.on("change", ({ source, changes }) => {
      if (source !== "remote") {
        for (const { addr, newValue: value } of changes) {
          const edit = { row: addr.row - top, col: addr.col, content: contentOf(value) };
          this.options.onOwnEdit(edit, grid.store.getCell(addr).resolved);
        }
      }
      this.options.onChange(grid);
    });
    this.options.onChange(grid);
  }

  /**
   * The plan went on without this person: load it as the server has it, and put the waiting
   * changes on top. Where both changed the same number, the one that arrives now stays.
   * `recoverConflict` would keep the grid, but it can miss such a number behind another
   * waiting change.
   */
  private async join(): Promise<void> {
    if (this.is_joining) return;
    this.is_joining = true;
    const before = this.opened;
    const document_now = await this.link.load(DOCUMENT);
    const waiting = before.sync.pendingCommits();
    const selection = before.grid.getSelection();
    before.sync.destroy();
    before.grid.destroy();
    await this.show(document_now, selection?.kind === "cell" ? selection.addr : this.options.start);
    this.is_joining = false;
    for (const { operations } of waiting) {
      this.grid.applyTransaction({ patches: [...operations] });
    }
    await this.send();
    this.options.onState();
  }
}
