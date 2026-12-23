import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { type CaseRun, PROTOCOL, type Surface } from "./types.js";
import type { CaseRequest, WorkerReply } from "./worker.js";

const WORKER = "scripts/engine-compare/worker.ts";
const REPOSITORY = fileURLToPath(new URL("../..", import.meta.url));
/** Cases one process runs before a new one takes over, which bounds what it can leak. */
const CASES_PER_PROCESS = 2_000;
const START_TIMEOUT_MS = 300_000;
/** Hangs after which a build has shown its problem, and waiting long for each more one tells nothing. */
const HANGS_WAITED_FOR = 5;
const OFTEN_HUNG_TIMEOUT_MS = 2_000;

type Reply = WorkerReply | { ended: string } | { late: true };

/**
 * The worker that drives the build in `directory`. A build inside a checkout
 * is driven by that checkout's worker, so each side of a comparison keeps
 * calling its own exported API when that changes; an unpacked release is
 * driven by this one.
 */
function worker_for(directory: string): string {
  const own = resolve(directory, "../..", WORKER);
  return existsSync(own) ? own : resolve(REPOSITORY, WORKER);
}

/** One build of the engine, run in a process that is replaced when a case ends or hangs it. */
export class EngineProcess {
  private child: ReturnType<typeof Bun.spawn> | undefined;
  private cases = 0;
  private hangs = 0;
  private receive: (reply: Reply) => void = () => {};
  surface: Surface | undefined;

  constructor(
    readonly directory: string,
    private readonly timeout_ms: number,
  ) {}

  get hangsOften(): boolean {
    return this.hangs >= HANGS_WAITED_FOR;
  }

  async run(request: CaseRequest, wanted_timeout_ms?: number): Promise<CaseRun> {
    const timeout_ms =
      wanted_timeout_ms ?? (this.hangsOften ? OFTEN_HUNG_TIMEOUT_MS : this.timeout_ms);
    if (this.cases >= CASES_PER_PROCESS) this.stop();
    if (!this.child) await this.start();
    this.cases += 1;
    const answer = this.answer(timeout_ms);
    this.child?.send(request);
    const reply = await answer;
    if ("run" in reply) return reply.run;
    this.stop();
    if ("late" in reply && wanted_timeout_ms === undefined) this.hangs += 1;
    const failure =
      "late" in reply
        ? { kind: "hang" as const, step: -1, message: `no result in ${timeout_ms / 1000} s` }
        : { kind: "exit" as const, step: -1, message: "ended" in reply ? reply.ended : "no run" };
    return { hashes: [], details: {}, inconsistencies: [], partlyRead: 0, failure, called: [] };
  }

  async start(): Promise<Surface> {
    const answer = this.answer(START_TIMEOUT_MS);
    const child = Bun.spawn([process.execPath, worker_for(this.directory), this.directory], {
      stdio: ["ignore", "ignore", "inherit"],
      serialization: "json",
      ipc: (message: WorkerReply) => this.receive(message),
      onExit: (ended, code, signal) => {
        // A process that was replaced ends later, and must not answer for the new one.
        if (ended === this.child) {
          this.receive({ ended: `the process ended with ${signal ?? `code ${code}`}` });
        }
      },
    });

    this.child = child;
    const reply = await answer;

    if (!("surface" in reply)) {
      const reason = "ended" in reply ? reply.ended : `no answer in ${START_TIMEOUT_MS / 1000} s`;
      throw new Error(`${this.directory} did not start as an engine: ${reason}`);
    }

    if (reply.surface.protocol !== PROTOCOL) {
      throw new Error(
        `${this.directory} has a worker for other cases (${reply.surface.protocol}, not ${PROTOCOL}). ` +
          "Copy this checkout's scripts/engine-compare folder into the other one.",
      );
    }

    this.surface = reply.surface;
    return reply.surface;
  }

  private answer(timeout_ms: number): Promise<Reply> {
    const { promise, resolve } = Promise.withResolvers<Reply>();
    const timer = setTimeout(() => resolve({ late: true }), timeout_ms);
    this.receive = (reply) => {
      clearTimeout(timer);
      resolve(reply);
    };

    return promise;
  }

  stop(): void {
    this.receive = () => {};
    this.child?.kill("SIGKILL");
    this.child = undefined;
    this.cases = 0;
  }
}
