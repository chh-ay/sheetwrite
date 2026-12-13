---
---

The engine packages' build scripts run `wasm-pack` through `scripts/wasm-pack.ts`, so `wasm-opt` reuses its cached output for an unchanged engine. The published files do not change.
