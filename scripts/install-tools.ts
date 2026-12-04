import { chmod, copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { basename, join } from "node:path";

import { chromium } from "@playwright/test";

import { runInherited } from "./script-io.js";
import { WASM_PACK_VERSION } from "./workspace-tooling.js";

/**
 * Installs the reviewed tools that builds and checks run:
 *
 *   bun scripts/install-tools.ts wasm-pack     checksum-pinned wasm-pack, into Cargo's bin directory
 *   bun scripts/install-tools.ts rust-checks   checksum-pinned `typos` and `cargo-deny`, which
 *                                              `bun scripts/rust-lint.ts` runs, into the same place
 *   bun scripts/install-tools.ts chromium      the locked Playwright Chromium
 */
interface ToolRelease {
  readonly url: string;
  readonly sha256: string;
  /** The executable's path inside the archive; the installed file takes its name. */
  readonly member: string;
}

/** Releases by `${process.platform}-${process.arch}`. */
type ToolReleases = Readonly<Record<string, ToolRelease>>;

const TYPOS_VERSION = "1.53.0";
const CARGO_DENY_VERSION = "0.22.3";

const wasm_pack_release = (target: string, sha256: string): ToolRelease => {
  const name = `wasm-pack-v${WASM_PACK_VERSION}-${target}`;
  return {
    url: `https://github.com/wasm-bindgen/wasm-pack/releases/download/v${WASM_PACK_VERSION}/${name}.tar.gz`,
    sha256,
    member: `${name}/wasm-pack${target.endsWith("-windows-msvc") ? ".exe" : ""}`,
  };
};

const typos_release = (target: string, sha256: string): ToolRelease => ({
  url: `https://github.com/crate-ci/typos/releases/download/v${TYPOS_VERSION}/typos-v${TYPOS_VERSION}-${target}.tar.gz`,
  sha256,
  member: "./typos",
});

const cargo_deny_release = (target: string, sha256: string): ToolRelease => ({
  url: `https://github.com/EmbarkStudios/cargo-deny/releases/download/${CARGO_DENY_VERSION}/cargo-deny-${CARGO_DENY_VERSION}-${target}.tar.gz`,
  sha256,
  member: `cargo-deny-${CARGO_DENY_VERSION}-${target}/cargo-deny`,
});

const WASM_PACK: ToolReleases = {
  "darwin-arm64": wasm_pack_release(
    "aarch64-apple-darwin",
    "bcaf2a418ae39c874b072ea122fec58e11970862cbd8fd4eca2f00a17f76c536",
  ),
  "darwin-x64": wasm_pack_release(
    "x86_64-apple-darwin",
    "9387715ad345a1fe58751d60c80f49d9139957540728bafd0668d005a37cef62",
  ),
  "linux-arm64": wasm_pack_release(
    "aarch64-unknown-linux-musl",
    "7004853c7925ae1984033b5f25866ec604bbc921ef956d5e6c5595bc5af6d30c",
  ),
  "linux-x64": wasm_pack_release(
    "x86_64-unknown-linux-musl",
    "410101009739b9d01c7d5affaaad6e9c9a24b4cba6791a4805db8e89b9bf7af2",
  ),
  "win32-x64": wasm_pack_release(
    "x86_64-pc-windows-msvc",
    "80afe1f95aaa3f7442917c4457c8316bd1a383c1f27eb0e40601ff3ee3217583",
  ),
};

const TYPOS: ToolReleases = {
  "darwin-arm64": typos_release(
    "aarch64-apple-darwin",
    "a4877e9ec7062dcd4115a65184c31452dbdc59f06e42c81e13a2230710d92717",
  ),
  "linux-x64": typos_release(
    "x86_64-unknown-linux-musl",
    "e9f7ad767336661a22b4977e929bdb8fef3d3d1ddb630e0cace651058e762681",
  ),
};

const CARGO_DENY: ToolReleases = {
  "darwin-arm64": cargo_deny_release(
    "aarch64-apple-darwin",
    "be9bf38764d7b87998a27cd1897e507161bd6ac18fca12609cb292b6853ba4c9",
  ),
  "linux-x64": cargo_deny_release(
    "x86_64-unknown-linux-musl",
    "f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c",
  ),
};

/** Downloads a reviewed release, checks its digest and copies its executable into Cargo's bin. */
async function install_binary(name: string, releases: ToolReleases): Promise<void> {
  const platform = `${process.platform}-${process.arch}`;
  const release = releases[platform];
  if (release === undefined) throw new Error(`No reviewed ${name} binary for ${platform}`);

  const response = await fetch(release.url, { redirect: "follow" });
  if (!response.ok) throw new Error(`Unable to download ${release.url}: HTTP ${response.status}`);
  const archive = new Uint8Array(await response.arrayBuffer());
  const digest = new Bun.CryptoHasher("sha256").update(archive).digest("hex");
  if (digest !== release.sha256) {
    throw new Error(
      `Checksum mismatch for ${release.url}: expected ${release.sha256}, received ${digest}`,
    );
  }

  const cargo_bin = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "bin");
  await mkdir(cargo_bin, { recursive: true });
  const temporary_root = await mkdtemp(join(tmpdir(), `sheetwrite-${name}-`));
  try {
    const archive_path = join(temporary_root, "release.tar.gz");
    await writeFile(archive_path, archive);
    await runInherited(["tar", "-xzf", archive_path, "-C", temporary_root, release.member]);
    const destination = join(cargo_bin, basename(release.member));
    await copyFile(join(temporary_root, release.member), destination);
    if (process.platform !== "win32") await chmod(destination, 0o755);
    await runInherited([destination, "--version"]);
  } finally {
    await rm(temporary_root, { recursive: true, force: true });
  }
}

/** Why Chromium cannot start, or undefined when it starts. */
async function chromium_start_failure(): Promise<string | undefined> {
  try {
    const browser = await chromium.launch({ headless: true });
    await browser.close();
    return undefined;
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
}

/**
 * Installs Chromium for the CI jobs that run it on the runner itself (Browser
 * Smoke runs in the Playwright image instead).
 *
 * GitHub's Ubuntu image already has every library Chromium loads.
 * `playwright install --with-deps` adds only fonts, which these checks never
 * look at, and it makes every job depend on the Ubuntu apt mirrors, so an
 * apt mirror outage fails every pull request. So the system packages are
 * installed only when Chromium cannot start without them.
 */
async function install_chromium(): Promise<void> {
  await runInherited(["bun", "x", "playwright", "install", "chromium"]);
  const failure = await chromium_start_failure();
  if (failure === undefined) return;
  console.warn(
    `Chromium cannot start on this machine; installing its system packages.\n${failure}`,
  );
  await runInherited(["bun", "x", "playwright", "install-deps", "chromium"]);
  const retry_failure = await chromium_start_failure();
  if (retry_failure !== undefined)
    throw new Error(`Chromium still cannot start:\n${retry_failure}`);
}

const INSTALLERS: Readonly<Record<string, () => Promise<void>>> = {
  "wasm-pack": () => install_binary("wasm-pack", WASM_PACK),
  "rust-checks": async () => {
    await install_binary("typos", TYPOS);
    await install_binary("cargo-deny", CARGO_DENY);
  },
  chromium: install_chromium,
};

async function main(tools: readonly string[]): Promise<void> {
  if (tools.length === 0) {
    throw new Error(
      `Usage: bun scripts/install-tools.ts <${Object.keys(INSTALLERS).join("|")}>...`,
    );
  }
  for (const tool of tools) {
    const install = INSTALLERS[tool];
    if (install === undefined) throw new Error(`Unknown tool ${tool}`);
    await install();
  }
}

if (import.meta.main) {
  main(process.argv.slice(2)).catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
  });
}
