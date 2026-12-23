/** Work this long between pauses leaves room for a frame at 60 Hz. */
const TURN_MS = 8;

/**
 * Lets the page handle input, paint and run its timers. `scheduler.yield()` comes back before
 * timers and messages, so an app's own would stand still until the work is over.
 */
function next_turn(): Promise<void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  const { port1, port2 } = new MessageChannel();
  port1.onmessage = () => {
    port1.close();
    resolve();
  };

  port2.postMessage(null);
  return promise;
}

/** Splits long work into short turns of the event loop. */
export class PageTurns {
  private started = performance.now();

  get isOver(): boolean {
    return performance.now() - this.started >= TURN_MS;
  }

  async pause(): Promise<void> {
    await next_turn();
    this.started = performance.now();
  }
}
