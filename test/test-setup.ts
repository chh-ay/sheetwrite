// Registers a DOM (happy-dom) for tests that mount the grid. Node-only logic
// tests ignore the extra globals.
import { GlobalRegistrator } from "@happy-dom/global-registrator";

import { preloadGridUi } from "../packages/core/src/lazy-ui.js";

if (typeof document === "undefined") {
  GlobalRegistrator.register();
  // happy-dom 21 replaces the runtime's Response with one that lacks the
  // standard `bytes()`, which Bun, Node and every browser have. Shiki (through
  // expressive-code, which the docs tests run) loads its grammars with it.
  // Each happy-dom window's Response extends one shared implementation, so
  // the method goes there and survives a later registration (the bench DOM
  // setup registers a fresh window in the same run).
  const response_implementation: object = Object.getPrototypeOf(Response.prototype);
  if (!("bytes" in response_implementation)) {
    Object.defineProperty(response_implementation, "bytes", {
      configurable: true,
      writable: true,
      async value(this: Response): Promise<Uint8Array> {
        return new Uint8Array(await this.arrayBuffer());
      },
    });
  }
}

// Tests mount grids as a page does once the grid UI that loads on first use
// has preloaded (packages/core/src/lazy-ui.ts), so a right-click opens its
// menu at once. The browser specs cover the load itself.
await preloadGridUi();
