import { afterAll, afterEach, beforeAll, expect, it } from "bun:test";
import { createServer, type Server } from "node:net";

import { open_docs_server } from "./ui-sweep/server.mjs";

// The sweep runs outside a page. The test setup installs happy-dom's `fetch`,
// which prints a refused connection as an error although the caller handles it.
const page_fetch = globalThis.fetch;
beforeAll(() => {
  globalThis.fetch = Bun.fetch;
});
afterAll(() => {
  globalThis.fetch = page_fetch;
});

const servers: Server[] = [];

afterEach(() => {
  for (const server of servers.splice(0)) server.close();
});

/** A port this process listens on, as another checkout's docs server would. */
function hold_port(): Promise<number> {
  const { promise, resolve, reject } = Promise.withResolvers<number>();
  const server = createServer();
  servers.push(server);
  server.listen(0, "127.0.0.1", () => {
    const address = server.address();
    if (address === null || typeof address === "string") reject(new Error("no port"));
    else resolve(address.port);
  });
  return promise;
}

it("refuses a requested port that another process holds, and names that process", async () => {
  const port = await hold_port();
  const opened = open_docs_server({ checkout: process.cwd(), port });
  // The refusal names the port and the holder's process, whatever its words.
  await expect(opened).rejects.toThrow(String(port));
  await expect(opened).rejects.toThrow(String(process.pid));
});

it("reuses a server only where one answers", async () => {
  // The port is free again once the holder closes, so nothing answers there.
  const port = await hold_port();
  servers.splice(0).forEach((server) => server.close());
  await expect(open_docs_server({ checkout: process.cwd(), reuse: port })).rejects.toThrow(
    `127.0.0.1:${port}`,
  );
});
