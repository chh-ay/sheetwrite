/**
 * One document that several people edit, as the home page and the Sync
 * showcase show it: a server in the page, a connection for each person that
 * can be cut, and each person's sheet.
 *
 * The new sync of 0.9.0 replaces this file.
 */
import {
  type CellAddress,
  type Grid,
  MemoryPersistenceAdapter,
  type PersistenceAdapter,
  type PersistenceCommitRequest,
  type PersistenceCommitResponse,
  type RemoteOperationSource,
  type VersionedOperation,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { SyncCoordinator } from "@sheetwrite/core/sync";

type Listener = (operation: VersionedOperation) => void;
export type SharedDocument = WorkbookSnapshot & { readonly documentId: string };

/** The server of this page: it puts the changes in order, keeps them, and tells everybody. */
export class PageServer implements PersistenceAdapter, RemoteOperationSource {
  readonly documentId: string;
  private readonly store: MemoryPersistenceAdapter;
  private readonly listeners = new Set<Listener>();

  constructor(first: SharedDocument) {
    this.documentId = first.documentId;
    this.store = new MemoryPersistenceAdapter(first);
  }

  load(): Promise<WorkbookSnapshot> {
    return this.store.load(this.documentId);
  }

  async commit(request: PersistenceCommitRequest): Promise<PersistenceCommitResponse> {
    const response = await this.store.commit(request);
    if (response.status === "applied") {
      const { clientMutationId, operations } = request;
      for (const listener of this.listeners) {
        listener(structuredClone({ version: response.version, clientMutationId, operations }));
      }
    }
    return response;
  }

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }
}

/** One person's connection. While it is cut, it keeps what the server says for later. */
class Connection implements PersistenceAdapter, RemoteOperationSource {
  private readonly kept: VersionedOperation[] = [];
  private listener: Listener | undefined;
  private is_open = true;
  /** The sheet holds everything up to this version already. */
  private known_version = 0;

  constructor(private readonly server: PageServer) {
    server.subscribe((operation) => {
      this.kept.push(operation);
      this.pass();
    });
  }

  get isOpen(): boolean {
    return this.is_open;
  }

  /** The changes that this person hasn't seen yet. */
  get waitingCount(): number {
    return this.kept.length;
  }

  open(is_open: boolean): void {
    this.is_open = is_open;
    this.pass();
  }

  startFrom(version: number): void {
    this.known_version = version;
  }

  load(): Promise<WorkbookSnapshot> {
    return this.server.load();
  }

  async commit(request: PersistenceCommitRequest): Promise<PersistenceCommitResponse> {
    if (!this.is_open) throw new DOMException("This connection is cut", "AbortError");
    return this.server.commit(request);
  }

  subscribe(listener: Listener): () => void {
    this.listener = listener;
    this.pass();
    return () => {
      if (this.listener === listener) this.listener = undefined;
    };
  }

  private pass(): void {
    while (this.is_open && this.listener !== undefined) {
      const operation = this.kept.shift();
      if (operation === undefined) return;
      if (operation.version > this.known_version) this.listener(operation);
    }
  }
}

export interface SharedSheetOptions {
  readonly server: PageServer;
  /** Names this person's changes; everybody has another name. */
  readonly author: string;
  /**
   * Shows the document in a new grid: at the start, and again when the document
   * went on without this person. `chosen` is the cell they stood on.
   */
  openGrid(document: WorkbookSnapshot, chosen?: CellAddress): Promise<Grid>;
  /** The connection or what waits for it has changed. */
  onState(): void;
}

/** One person's sheet: a grid, its connection, and the coordinator that keeps both in step. */
export class SharedSheet {
  private readonly connection: Connection;
  private opened: { readonly grid: Grid; readonly sync: SyncCoordinator } | undefined;
  private next_mutation = 1;
  private is_joining = false;

  private constructor(private readonly options: SharedSheetOptions) {
    this.connection = new Connection(options.server);
  }

  static async open(options: SharedSheetOptions): Promise<SharedSheet> {
    const sheet = new SharedSheet(options);
    await sheet.show(await options.server.load());
    return sheet;
  }

  /** The grid that shows the document, or nothing while the document is loaded again. */
  get grid(): Grid | undefined {
    return this.is_joining ? undefined : this.shown.grid;
  }

  get isConnected(): boolean {
    return this.connection.isOpen;
  }

  /** The last version of the document that this sheet shows. */
  get version(): number {
    return this.shown.sync.state.serverVersion;
  }

  /** The person's own changes that the server doesn't have yet. */
  get unsentCount(): number {
    return this.shown.sync.state.pendingCount;
  }

  /** The others' changes that wait for this person's connection. */
  get unseenCount(): number {
    return this.connection.waitingCount;
  }

  /** Cuts the connection or puts it back; then what waits goes both ways. */
  setConnected(is_connected: boolean): void {
    if (is_connected) this.connection.open(true);
    this.shown.sync.setOnline(is_connected);
    if (is_connected) void this.send();
    else this.connection.open(false);
    this.options.onState();
  }

  destroy(): void {
    this.connection.open(false);
    this.shown.sync.destroy();
    this.shown.grid.destroy();
  }

  private get shown() {
    if (this.opened === undefined) throw new Error("This person's sheet has no grid yet");
    return this.opened;
  }

  private async show(document_now: WorkbookSnapshot, chosen?: CellAddress): Promise<void> {
    const grid = await this.options.openGrid(document_now, chosen);
    const version = document_now.version ?? 0;
    this.connection.startFrom(version);
    const { author, server } = this.options;
    const sync = new SyncCoordinator(grid, this.connection, {
      documentId: server.documentId,
      serverVersion: version,
      authorId: author,
      createMutationId: () => `${author}-${this.next_mutation++}`,
    });
    this.opened = { grid, sync };
    sync.on((event) => {
      this.options.onState();
      if (event.type === "pending" && this.connection.isOpen) void this.send();
      if (event.type === "conflict") void this.join();
    });
    sync.subscribe(this.connection);
  }

  /** Sends what waits. A change that can't leave now goes with the next one. */
  private async send(): Promise<void> {
    try {
      await this.shown.sync.flush();
    } catch (error) {
      // A cut connection and a sheet that is loaded again both stop a send on purpose.
      const is_stopped = error instanceof DOMException && error.name === "AbortError";
      if (!is_stopped && this.connection.isOpen) {
        console.error("A change did not reach the server", error);
      }
    }
  }

  /**
   * The document went on without this person: load it as the server has it, and
   * put the waiting changes on top. Where both changed the same cell, the change
   * that arrives now stays. `recoverConflict` would keep the grid, but it can
   * miss such a cell behind another waiting change (#2332).
   */
  private async join(): Promise<void> {
    if (this.is_joining) return;
    this.is_joining = true;
    const { grid, sync } = this.shown;
    const document_now = await this.connection.load();
    const waiting = sync.pendingCommits();
    const selection = grid.getSelection();
    sync.destroy();
    grid.destroy();
    await this.show(document_now, selection?.kind === "cell" ? selection.addr : undefined);
    this.is_joining = false;
    for (const { operations } of waiting) {
      this.shown.grid.applyTransaction({ patches: [...operations] });
    }
    await this.send();
    this.options.onState();
  }
}
