/** What a grid does in the frame that all grids of a page share. */
export interface FramePart {
  read(): void;
  draw(): void;
}

const ordered = new Set<FramePart>();

/** One frame for the page: first all read, then all draw. Nobody waits in it. */
export function orderFrame(part: FramePart): void {
  if (ordered.size === 0) requestAnimationFrame(runFrame);
  ordered.add(part);
}

export function cancelFrame(part: FramePart): void {
  ordered.delete(part);
}

function runFrame(): void {
  const parts = [...ordered];
  ordered.clear();

  const ready = parts.filter((part) => succeeds(() => part.read()));
  for (const part of ready) succeeds(() => part.draw());
}

/** A grid that throws doesn't take its neighbour's picture away. */
function succeeds(step: () => void): boolean {
  try {
    step();
    return true;
  } catch (error) {
    reportError(error);
    return false;
  }
}
