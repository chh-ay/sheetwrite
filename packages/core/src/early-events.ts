/** Keeps what a grid tells while the app can't listen yet. */

import type { GridEvents } from "./types/grid.js";

/** Everyone who listens to a grid, by event. */
export type GridListeners = { [K in keyof GridEvents]: Set<(event: GridEvents[K]) => void> };

/**
 * Keeps every event from now on, except the command state, which is only
 * worked out for a listener. The result stops it and returns what sends the
 * kept events to the listeners of that time.
 */
export function recordEvents(listeners: GridListeners): () => () => void {
  const kept: (() => void)[] = [];
  const stops: (() => void)[] = [];

  const record = <E extends keyof GridEvents>(name: E): void => {
    const own: GridListeners[E] = listeners[name];
    const keep = (event: GridEvents[E]): void => {
      kept.push(() => {
        for (const listener of own) {
          try {
            listener(event);
          } catch (error) {
            // One listener that throws must not cost the app the later events.
            reportError(error);
          }
        }
      });
    };
    own.add(keep);
    stops.push(() => own.delete(keep));
  };
  for (const name of Object.keys(listeners) as (keyof GridEvents)[]) {
    if (name !== "command-state-change") record(name);
  }

  return () => {
    for (const stop of stops) stop();
    return () => {
      for (const send of kept.splice(0)) send();
    };
  };
}
