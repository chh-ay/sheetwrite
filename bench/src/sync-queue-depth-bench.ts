/**
 * Offline sync queue depth benchmark.
 *
 * Queues N offline commits through a mounted Grid and a SyncCoordinator that
 * never sends, then times single local commits on top of that queue. A commit
 * should cost the same at any queue depth; growth with depth means some step
 * of the commit, state, or send path still walks the whole queue.
 *
 * Every depth validates the queue afterwards (commit count, base-version
 * chain, unique mutation IDs, last value), so a broken run fails instead of
 * reporting a number.
 *
 * Each depth runs in its own process, so `maxRssMiB` is that depth's peak
 * resident memory. `retainedHeapMiB` is the JS heap the queued commits keep
 * alive (pending records plus the Grid's own history of them), after a full GC.
 *
 * Each depth also times draining a pending-record queue of that depth the way
 * acknowledgements remove records: `drainMs` acknowledges the head every time,
 * `drainSwappedMs` acknowledges each pair of records second-first, so every
 * other removal is not the head. Both are the whole drain, median of
 * {@link DRAIN_SAMPLES} fresh queues; a drain that leaves the queue out of
 * order or not empty fails the run.
 *
 * Timing: `bun run src/sync-queue-depth-bench.ts [--depths 0,1000,5000,10000]`.
 * Prints one JSON line per depth: median and p95 per commit, memory, and the
 * two drain medians.
 */
import "./dom-setup.js";
import { fullGC, heapStats } from "bun:jsc";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import {
  type CellAddress,
  type Column,
  createGrid,
  type Grid,
  initSheetwrite,
  MemoryPersistenceAdapter,
  type WorkbookSnapshot,
} from "../../packages/core/src/index.js";
import { SyncCoordinator } from "../../packages/core/src/sync-entry.js";
import { PendingRecordQueue } from "../../packages/core/src/sync-queue.js";
import { installCanvasTestStubs } from "../../packages/core/src/testing.js";
import type { SyncMutationRecord } from "../../packages/core/src/types/transaction.js";
import { optionValue } from "./cli-options.js";
import { collect, forceGc, summarize } from "./stats.js";

const WASM_PATH = new URL("../../packages/wasm/pkg/sheetwrite_wasm_bg.wasm", import.meta.url);
const BYTES_PER_MIB = 1024 * 1024;
const KIB_PER_MIB = 1024;

const SHEET = "s1";
const DOCUMENT_ID = "sync-queue-depth-bench";
const DEFAULT_DEPTHS = [0, 1_000, 5_000, 10_000] as const;
/** Rows written in turn, so each commit is a small single-cell change. */
const COMMIT_ROWS = 64;
const COLUMNS: Column[] = [{ key: "c0", header: "C0", type: "number", width: 80 }];
const WARMUP_COMMITS = 20;
const TIMED_COMMITS = 101;
/** Queue depth of the discarded first run; deep enough to compile the commit path. */
const JIT_WARMUP_DEPTH = 1_000;
/** Room for the deepest queue plus every warm-up and timed commit. */
const PENDING_HEADROOM = WARMUP_COMMITS + TIMED_COMMITS;
const DRAIN_WARMUPS = 5;
const DRAIN_SAMPLES = 21;

interface DepthResult {
  readonly depth: number;
  readonly medianMs: number;
  readonly p95Ms: number;
  readonly samples: number;
  readonly retainedHeapMiB: number;
  readonly maxRssMiB: number;
  readonly drainMs: number;
  readonly drainSwappedMs: number;
}

function fail(message: string): never {
  throw new Error(`sync-queue-depth: ${message}`);
}

function parse_depths(argv: readonly string[]): readonly number[] {
  const value = optionValue(argv, "--depths");
  if (value === undefined) return DEFAULT_DEPTHS;
  return value.split(",").map((part) => {
    const depth = Number(part);
    if (!Number.isInteger(depth) || depth < 0) fail(`invalid depth ${part}`);
    return depth;
  });
}

function cell_address(row: number): CellAddress {
  return { sheet: SHEET, row, col: 0 };
}

function snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    documentId: DOCUMENT_ID,
    version: 0,
    workbook: { activeSheet: SHEET },
    sheets: [
      { id: SHEET, name: "Queue", order: 0, rowCount: COMMIT_ROWS, columns: COLUMNS, cells: [] },
    ],
  };
}

/** Commit number `commit` writes its own number, so the last value names the last commit. */
function commit_one(grid: Grid, commit: number): void {
  const result = grid.applyTransaction({
    patches: [
      {
        op: "set",
        addr: cell_address(commit % COMMIT_ROWS),
        value: { kind: "literal", value: commit },
      },
    ],
  });
  if (result.status !== "applied") fail(`commit ${commit} was ${result.status}`);
}

function validate_queue(coordinator: SyncCoordinator, expected: number): void {
  if (coordinator.pendingCount !== expected) {
    fail(`queue holds ${coordinator.pendingCount} commits, expected ${expected}`);
  }
  const { activity } = coordinator.state;
  if (activity !== "pending") fail(`queue activity is ${activity}`);
  const records = coordinator.pendingCommits();
  const ids = new Set<string>();
  for (let index = 0; index < records.length; index += 1) {
    const record = records[index];
    if (record === undefined) fail(`queue lost record ${index}`);
    if (record.baseVersion !== index) {
      fail(`record ${index} has base version ${record.baseVersion}`);
    }
    if (record.status !== "pending") fail(`record ${index} is ${record.status}`);
    ids.add(record.clientMutationId);
  }
  if (ids.size !== expected) fail("queue reused a mutation identity");
  const last_operation = records[records.length - 1]?.operations[0];
  if (
    last_operation?.op !== "set" ||
    last_operation.value.kind !== "literal" ||
    last_operation.value.value !== expected - 1
  ) {
    fail("queue does not carry the last committed value");
  }
}

function collect_garbage(): void {
  forceGc();
  fullGC();
}

function measure_depth(
  depth: number,
): Omit<DepthResult, "maxRssMiB" | "drainMs" | "drainSwappedMs"> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGrid(host, {
    workbook: {
      activeSheet: SHEET,
      sheets: [{ id: SHEET, name: "Queue", rowCount: COMMIT_ROWS, columns: COLUMNS }],
    },
    config: { toolbar: false, find: false, contextMenu: false },
  });
  const coordinator = new SyncCoordinator(grid, new MemoryPersistenceAdapter(snapshot()), {
    documentId: DOCUMENT_ID,
    serverVersion: 0,
    initialConnection: "offline",
    limits: { maxPendingCommits: depth + PENDING_HEADROOM },
  });
  try {
    collect_garbage();
    const heap_before = heapStats().heapSize;
    let commit = 0;
    while (commit < depth) commit_one(grid, commit++);
    const samples_ms = collect(() => commit_one(grid, commit++), {
      warmup: WARMUP_COMMITS,
      iters: TIMED_COMMITS,
    });
    validate_queue(coordinator, commit);
    collect_garbage();
    const retained_heap_mi_b = (heapStats().heapSize - heap_before) / BYTES_PER_MIB;
    const stat = summarize(samples_ms);
    return {
      depth,
      medianMs: stat.median,
      p95Ms: stat.p95,
      samples: stat.iters,
      retainedHeapMiB: retained_heap_mi_b,
    };
  } finally {
    coordinator.destroy();
    grid.destroy();
    host.remove();
  }
}

function drain_records(depth: number): SyncMutationRecord[] {
  return Array.from({ length: depth }, (_, index) => ({
    documentId: DOCUMENT_ID,
    baseVersion: index,
    clientMutationId: `drain-${index}`,
    operations: [],
    status: "pending",
  }));
}

/** Mutation IDs in acknowledgement order; `swapped` exchanges each pair. */
function acknowledgement_order(records: readonly SyncMutationRecord[], swapped: boolean): string[] {
  const ids = records.map((record) => record.clientMutationId);
  if (swapped) {
    for (let index = 0; index + 1 < ids.length; index += 2) {
      const first = ids[index];
      const second = ids[index + 1];
      if (first === undefined || second === undefined) fail("drain lost a mutation identity");
      ids[index] = second;
      ids[index + 1] = first;
    }
  }
  return ids;
}

function filled_queue(records: readonly SyncMutationRecord[]): PendingRecordQueue {
  const queue = new PendingRecordQueue();
  for (const record of records) queue.add(record);
  return queue;
}

function assert_drained(queue: PendingRecordQueue): void {
  if (queue.head() !== undefined || queue.versionCount !== 0 || queue.count("pending") !== 0) {
    fail("drain left records in the queue");
  }
}

/** Untimed: after every acknowledgement the head is the oldest record still queued. */
function validate_drain(records: readonly SyncMutationRecord[], acks: readonly string[]): void {
  const queue = filled_queue(records);
  const acknowledged = new Set<string>();
  let oldest = 0;
  for (const id of acks) {
    queue.remove(id);
    acknowledged.add(id);
    while (oldest < records.length && acknowledged.has(records[oldest]?.clientMutationId ?? "")) {
      oldest += 1;
    }
    if (queue.head() !== records[oldest]) fail(`drain head is wrong after ${id}`);
  }
  assert_drained(queue);
}

function measure_drain(depth: number, swapped: boolean): number {
  const records = drain_records(depth);
  const acks = acknowledgement_order(records, swapped);
  validate_drain(records, acks);
  let queue = filled_queue([]);
  const samples_ms = collect(
    () => {
      for (const id of acks) queue.remove(id);
    },
    {
      warmup: DRAIN_WARMUPS,
      iters: DRAIN_SAMPLES,
      before: () => {
        queue = filled_queue(records);
      },
      after: () => assert_drained(queue),
    },
  );
  return summarize(samples_ms).median;
}

async function run_worker(depth: number): Promise<DepthResult> {
  await initSheetwrite({ source: readFileSync(WASM_PATH) });
  const restore_canvas = installCanvasTestStubs();
  try {
    // The first Grid and coordinator in a process run cold code; discard them so
    // every depth is measured against an equally warm JIT.
    measure_depth(JIT_WARMUP_DEPTH);
    const result = measure_depth(depth);
    const max_rss_mi_b = process.resourceUsage().maxRSS / KIB_PER_MIB;
    return {
      ...result,
      maxRssMiB: max_rss_mi_b,
      drainMs: measure_drain(depth, false),
      drainSwappedMs: measure_drain(depth, true),
    };
  } finally {
    restore_canvas();
  }
}

function spawn_worker(depth: number): string {
  const child = Bun.spawnSync({
    cmd: [process.execPath, fileURLToPath(import.meta.url), "--worker", String(depth)],
    stdout: "pipe",
    stderr: "pipe",
  });
  if (child.exitCode !== 0) {
    fail(`depth ${depth} worker failed: ${child.stderr.toString() || child.stdout.toString()}`);
  }
  return child.stdout.toString();
}

const argv = process.argv.slice(2);
const worker = optionValue(argv, "--worker");
if (worker !== undefined) {
  const depth = Number(worker);
  process.stdout.write(`${JSON.stringify(await run_worker(depth))}\n`);
} else {
  for (const depth of parse_depths(argv)) process.stdout.write(spawn_worker(depth));
}
