/**
 * The docs server for a sweep of `checkout`. `reuse` measures the server
 * already on that port; `port` starts this checkout's server there and refuses
 * a busy port, naming what holds it; neither starts it on a free port.
 */
export function open_docs_server(options: {
  checkout: string;
  port?: number;
  reuse?: number;
}): Promise<{ site: string; stop: () => void }>;
