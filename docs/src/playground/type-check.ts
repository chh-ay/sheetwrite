import type { TypeCheckReply, TypeDiagnostic } from "./type-check-protocol.js";
import TypeCheckWorker from "./type-check-worker.ts?worker";

/**
 * Type checking for the playground, on the reader's request. The playground
 * imports this module only then; the first check starts the worker, which
 * downloads the TypeScript compiler from unpkg (about 14 MB) once, and later
 * checks of the same playground reuse it.
 */

/** What type checking shows. */
export type TypeCheckState =
  | { readonly kind: "off" }
  | { readonly kind: "waiting" }
  | { readonly kind: "loading" }
  | { readonly kind: "checked"; readonly diagnostics: readonly TypeDiagnostic[] }
  /** The compiler did not download from unpkg, or did not match its pinned hash. */
  | { readonly kind: "unavailable" }
  | { readonly kind: "failed"; readonly message: string };

/** One playground's checker: `check` sends the code; `onState` hears every state after it. */
export class TypeChecker {
  private worker: Worker | undefined;
  private latest = 0;

  constructor(private readonly on_state: (state: TypeCheckState) => void) {}

  check(code: string): void {
    const id = ++this.latest;
    if (this.worker === undefined) {
      this.worker = new TypeCheckWorker();
      this.worker.addEventListener("message", (event: MessageEvent<TypeCheckReply>) =>
        this.receive(event.data),
      );
      this.on_state({ kind: "loading" });
    }
    this.worker.postMessage({ id, code });
  }

  /** Stops the worker; a later `check` starts a new one. */
  stop(): void {
    this.worker?.terminate();
    this.worker = undefined;
  }

  private receive(reply: TypeCheckReply): void {
    // Only the newest code's reply is shown; an older one arrives while the reader types.
    if (reply.id !== this.latest) return;
    if (reply.type === "unavailable") {
      this.stop();
      this.on_state({ kind: "unavailable" });
      return;
    }
    if (reply.type === "failed") {
      this.stop();
      this.on_state({ kind: "failed", message: reply.message });
      return;
    }
    this.on_state({ kind: "checked", diagnostics: reply.diagnostics });
  }
}
