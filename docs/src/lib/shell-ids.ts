/** The menu drawer's id: the header renders it, lib/shell.ts opens it. */
export const NAVIGATION_DIALOG_ID = "sw-docs-navigation";

/**
 * Scrolls the sidebar so the current page sits in view, centred when it was
 * outside it. Self-contained: DocsShell runs it as an inline script after
 * the sidebar, before first paint.
 */
export function revealCurrentNavigation(): void {
  try {
    const list = document.querySelector(".sw-sidebar");
    const item = list?.querySelector('[aria-current="page"]');
    if (list && item) {
      const box = list.getBoundingClientRect();
      const row = item.getBoundingClientRect();
      if (row.top < box.top || row.bottom > box.bottom) {
        list.scrollTop += row.top - box.top - (box.height - row.height) / 2;
      }
    }
  } finally {
    // DocsShell's hold script hid the sidebar's links until now.
    delete document.documentElement.dataset.navReveal;
  }
}
