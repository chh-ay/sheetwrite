// The docs server the sweep measures. By default run.mjs starts this
// checkout's `scripts/serve-docs.ts` on a free port, so it never measures a
// server another checkout left running. A server already running is used only
// when the caller names its port (`--reuse-server <port>`).
import { spawn, spawnSync } from "node:child_process";
import { createServer } from "node:net";

const HOST = "127.0.0.1";
const SERVER_READY_TIMEOUT_MS = 60_000;
const SERVER_POLL_MS = 500;

/** Whether nothing listens on `port` of the loopback address. */
function port_is_free(port) {
  const { promise, resolve, reject } = Promise.withResolvers();
  const probe = createServer();
  probe.once("error", (error) => (error.code === "EADDRINUSE" ? resolve(false) : reject(error)));
  probe.listen(port, HOST, () => probe.close(() => resolve(true)));
  return promise;
}

/** A port the system has just handed out as free. */
function free_port() {
  const { promise, resolve, reject } = Promise.withResolvers();
  const probe = createServer();
  probe.once("error", reject);
  probe.listen(0, HOST, () => {
    const { port } = probe.address();
    probe.close(() => resolve(port));
  });
  return promise;
}

/**
 * What listens on `port`: its process ID, command and working directory as
 * `lsof` reports them, or a plain note where `lsof` is missing.
 */
function port_holder(port) {
  const listing = spawnSync("lsof", ["-nP", `-iTCP:${port}`, "-sTCP:LISTEN", "-Fpc"], {
    encoding: "utf8",
  });
  const pid = /^p(\d+)$/m.exec(listing.stdout ?? "")?.[1];
  if (pid === undefined) return "another process";
  const command = /^c(.+)$/m.exec(listing.stdout)?.[1] ?? "a process";
  const cwd = spawnSync("lsof", ["-a", "-p", pid, "-d", "cwd", "-Fn"], { encoding: "utf8" });
  // A removed directory comes back as an error note, not a path.
  const directory = /^n(\/.*)$/m.exec(cwd.stdout ?? "")?.[1];
  return `${command} (process ${pid}${directory === undefined ? "" : `, in ${directory}`})`;
}

async function answers(site) {
  return fetch(site).then(
    (response) => response.ok,
    () => false,
  );
}

/**
 * The docs server for a sweep of `checkout`: `{ site, stop }`.
 *
 * - `reuse`: the port of a server already running, used as it is.
 * - `port`: start this checkout's server on that port; a busy port is refused,
 *   naming what holds it.
 * - neither: start this checkout's server on a free port.
 */
export async function open_docs_server({ checkout, port, reuse }) {
  if (reuse !== undefined) {
    const site = `http://${HOST}:${reuse}`;
    const status = await fetch(site).then(
      (response) => (response.ok ? null : `it answers ${response.status}`),
      () => "nothing listens there",
    );
    if (status !== null) throw new Error(`--reuse-server: no docs home page at ${site}: ${status}`);
    return { site, stop: () => {} };
  }

  if (port !== undefined && !(await port_is_free(port))) {
    throw new Error(
      `port ${port} is held by ${port_holder(port)}: the sweep would measure that server, not this checkout's build. ` +
        `Leave SWEEP_PORT unset for a free port, or pass --reuse-server ${port} to measure that server on purpose.`,
    );
  }
  const chosen = port ?? (await free_port());
  const site = `http://${HOST}:${chosen}`;
  const server = spawn("bun", ["scripts/serve-docs.ts"], {
    cwd: checkout,
    env: { ...process.env, PORT: String(chosen) },
    stdio: "ignore",
  });
  // A server that exits before it answers did not bind the port: whatever
  // answers there later is someone else's.
  let exited = null;
  server.once("exit", (code, signal) => {
    exited = signal ?? code;
  });
  const deadline = Date.now() + SERVER_READY_TIMEOUT_MS;
  while (Date.now() < deadline) {
    if (exited !== null)
      throw new Error(`the docs server exited (${exited}) before it answered at ${site}`);
    if (await answers(site)) return { site, stop: () => server.kill() };
    await new Promise((resolve) => setTimeout(resolve, SERVER_POLL_MS));
  }
  server.kill();
  throw new Error(`the docs server did not answer at ${site}`);
}
