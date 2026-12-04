/** A stylesheet that never settles must not hold the Grid back for longer than this. */
const STYLES_WAIT_CAP_MS = 3_000;

/**
 * The route stylesheet can land after this page mounts, and the engine reads
 * its theme (and seeds the palette of its menus and find bar) from the host's
 * CSS variables at construction. Resolve once every pending stylesheet has
 * applied, so the first paint uses the site palette instead of engine defaults.
 */
export function whenStylesReady(): Promise<void> {
  const pending = Array.from(
    document.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"]'),
  ).filter((link) => link.sheet === null);
  if (pending.length === 0) return Promise.resolve();

  const applied = Promise.all(
    pending.map(
      (link) =>
        new Promise<void>((resolve) => {
          if (link.sheet !== null) {
            resolve();
            return;
          }

          const done = () => resolve();
          link.addEventListener("load", done, { once: true });
          link.addEventListener("error", done, { once: true });
        }),
    ),
  ).then(() => undefined);
  const cap = new Promise<void>((resolve) => window.setTimeout(resolve, STYLES_WAIT_CAP_MS));

  return Promise.race([applied, cap]);
}
