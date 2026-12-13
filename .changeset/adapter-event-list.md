---
"@sheetwrite/core": minor
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/svelte": patch
---

`@sheetwrite/core/adapter` exports the list of adapter events, `GRID_ADAPTER_EVENTS`, which maps each handler prop, such as `onGridChange`, to the event name the Vue adapter emits, such as `grid-change`. It also exports `forwardAdapterEvents`, which calls a host's current handlers when the grid fires their events, and `withoutAdapterEventHandlers`, which leaves the handler props out of the attributes put on the host. The React, Vue and Svelte adapters use them, so an event added to the grid reaches all three. Their props and events don't change.
