/**
 * Fades a loading cover (a host's fallback or the built-in skeleton) off the
 * grid's first frame, then calls `done`, which removes it. The fade is the
 * cover's CSS transition on `.sheetwrite-cover-out`. Under
 * `prefers-reduced-motion` the transition lasts 0s, no animation runs and
 * `done` runs at once, as it does in a DOM without Web Animations.
 */
export function fadeOutCover(cover: HTMLElement, done: () => void): void {
  cover.classList.add("sheetwrite-cover-out");
  const fades = typeof cover.getAnimations === "function" ? cover.getAnimations() : [];
  if (fades.length === 0) {
    done();
    return;
  }

  // A fade cancelled by a style change ends the cover's wait the same way.
  void Promise.all(fades.map((fade) => fade.finished)).then(done, done);
}
