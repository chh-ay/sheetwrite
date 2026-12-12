---
"@sheetwrite/svelte": patch
---

The Svelte package typechecks under TypeScript 7.1, which reads `.svelte` files through the Svelte content mapper (`@sveltejs/ts-content-mapper`, used by svelte-check 4.8). `SheetwriteGridProps` and `SheetwriteProps` are now re-exported from their own module; the components themselves never exported them, so a project that checked the package's source this way got "has no exported member" errors.
