// Runs the UI sweep against this checkout's built docs (README.md here):
// starts the docs server on a free port, runs the phases' shards in parallel
// and stops the server it started.
//
// Usage: node scripts/ui-sweep/run.mjs [pages|states|checks]… [--workers N]
//   [--engines chromium,webkit] [--widths 390,1440] [--pages <list file>]
//   [--reuse-server <port>]
import { spawn } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import { CAPTURE_WIDTHS, CHECKOUT, ENGINES, OUT } from "./common.mjs";
import { open_docs_server } from "./server.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const SITE_DIR = join(CHECKOUT, "docs/dist/client");

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const index = args.indexOf(`--${name}`);
  return index === -1 ? fallback : args[index + 1];
};
const phases = args.filter(
  (arg, index) => !arg.startsWith("--") && !args[index - 1]?.startsWith("--"),
);
const selected = phases.length ? phases : ["pages", "states"];
const workers = Number(option("workers", 4));
const engines = option("engines", ENGINES.join(",")).split(",");
/** The widths the phases run at; the `pages` and `checks` defaults are their own. */
const widths = option("widths", undefined)?.split(",");
/** A list of page addresses, one per line, instead of every built page. */
const page_list = option("pages", undefined);
/** The port of a docs server already running, to measure instead of starting one. */
const reuse_port = option("reuse-server", undefined);
/** `SWEEP_PORT` asks for the server on that port; unset is any free port. */
const requested_port = process.env.SWEEP_PORT;

/** Every built page's address, from the `index.html` files of the docs build. */
function built_pages(directory = SITE_DIR) {
  return readdirSync(directory).flatMap((name) => {
    const path = join(directory, name);
    if (statSync(path).isDirectory()) return built_pages(path);
    if (name !== "index.html") return [];
    const address = `/${relative(SITE_DIR, directory)}/`;
    return [address === "//" ? "/" : address];
  });
}

function run_node(script, script_args, env = {}) {
  const child = spawn(process.execPath, [join(HERE, script), ...script_args], {
    cwd: CHECKOUT,
    env: { ...process.env, ...env },
    stdio: "inherit",
  });
  return new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("exit", (code) =>
      code === 0
        ? resolve()
        : reject(new Error(`${script} ${script_args.join(" ")} exited with ${code}`)),
    );
  });
}

mkdirSync(OUT, { recursive: true });
const pages_file = join(OUT, "pages.txt");
if (page_list) copyFileSync(page_list, pages_file);
else if (existsSync(join(SITE_DIR, "index.html")))
  writeFileSync(pages_file, built_pages().sort().join("\n") + "\n");
else throw new Error("No docs build: run `bun run build:packages`, then `bun run build` in docs/.");

const server = await open_docs_server({
  checkout: CHECKOUT,
  port: requested_port === undefined ? undefined : Number(requested_port),
  reuse: reuse_port === undefined ? undefined : Number(reuse_port),
});
// The phases' scripts read the server's address from SWEEP_SITE (common.mjs).
const site_env = { SWEEP_SITE: server.site };
try {
  for (const phase of selected) {
    rmSync(join(OUT, `${phase}.jsonl`), { force: true });
    const jobs = [];
    if (phase === "pages" || phase === "checks") {
      const env = {
        ...site_env,
        ...(phase === "checks" ? { SWEEP_CHECKS_ONLY: "1" } : {}),
        ...(widths ? { SWEEP_WIDTHS: widths.join(",") } : {}),
      };
      const phase_engines = phase === "checks" ? ["chromium"] : engines;
      const shards = Math.max(1, Math.floor(workers / phase_engines.length));
      for (const engine of phase_engines)
        for (let shard = 0; shard < shards; shard++)
          jobs.push(
            run_node("pages.mjs", [engine, String(shard), String(shards), pages_file], env),
          );
    } else if (phase === "states") {
      const state_widths = widths ?? CAPTURE_WIDTHS;
      // The workers are shared out among the engine and width runs.
      const browsers = Math.max(1, Math.floor(workers / (engines.length * state_widths.length)));
      for (const engine of engines)
        for (const width of state_widths)
          jobs.push(
            run_node("states.mjs", [engine, width], {
              ...site_env,
              SWEEP_STATE_BROWSERS: String(browsers),
            }),
          );
    } else throw new Error(`unknown phase ${phase}: pages, states or checks`);
    await Promise.all(jobs);
    process.stdout.write(`${phase}: ${join(OUT, `${phase}.jsonl`)}\n`);
  }
} finally {
  server.stop();
}
