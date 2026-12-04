// Registers a DOM (happy-dom) for tests that mount the grid. Node-only logic
// tests ignore the extra globals.
import { GlobalRegistrator } from "@happy-dom/global-registrator";

import { preloadGridUi } from "./packages/core/src/lazy-ui.js";

if (typeof document === "undefined") {
  GlobalRegistrator.register();
}

// Tests mount grids as a page does once the grid UI that loads on first use
// has preloaded (packages/core/src/lazy-ui.ts), so a right-click opens its
// menu at once. The browser specs cover the load itself.
await preloadGridUi();
