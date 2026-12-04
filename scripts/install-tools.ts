import { chmod, copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { basename, join } from "node:path";

import { runInherited } from "./script-io.js";
import { MBX_VERSION, WASM_PACK_VERSION } from "./workspace-tooling.js";

/**
 * Installs the reviewed tools that builds and checks run:
 *
 *   bun scripts/install-tools.ts wasm-pack     checksum-pinned wasm-pack, into Cargo's bin directory
 *   bun scripts/install-tools.ts rust-checks   checksum-pinned `typos` and `cargo-deny`, which
 *                                              `bun scripts/rust-lint.ts` runs, into the same place
 *   bun scripts/install-tools.ts mbx           checksum-pinned mbx (mr boxington), the Cargo
 *                                              compiler cache CI runs, into the same place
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

const TYPOS_VERSION = "1.52.1";
const CARGO_DENY_VERSION = "0.20.2";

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
    "0abff4a03d670b6c00ea31d0e1608a72407e355f3d3765e9c30eb45cd5b7e318",
  ),
  "darwin-x64": wasm_pack_release(
    "x86_64-apple-darwin",
    "d3f1a4a33e95f8f0d7801b024e08624c479999ac96aa150908b2394015cd0363",
  ),
  "linux-arm64": wasm_pack_release(
    "aarch64-unknown-linux-musl",
    "e17ef0806381c3a0acb9c9ddad643a49facaa5a2ecf657a421d4d8f3357a24b7",
  ),
  "linux-x64": wasm_pack_release(
    "x86_64-unknown-linux-musl",
    "c09f971ecaed9a2efc80fdcea7a00ef6b53c7fadc8c57d1f61b53a6aa66b668a",
  ),
  "win32-x64": wasm_pack_release(
    "x86_64-pc-windows-msvc",
    "518dc51180c7bc864699c9279b3bc99025bc109123e0249a34ba34d130a509bf",
  ),
};

const TYPOS: ToolReleases = {
  "darwin-arm64": typos_release(
    "aarch64-apple-darwin",
    "e342c1ec32ea6f60a8b557cd75f30e7c604745131754acff295402a0a3d43263",
  ),
  "linux-x64": typos_release(
    "x86_64-unknown-linux-musl",
    "c034dbec8797cfa0c4548b3726c1eebbafcf703b8a17f15a961b037788eebcdd",
  ),
};

const CARGO_DENY: ToolReleases = {
  "darwin-arm64": cargo_deny_release(
    "aarch64-apple-darwin",
    "fe67d82a10d8597a3549364cb733a3f9cc1bfff9031b7ae46384a9f2a72090c3",
  ),
  "linux-x64": cargo_deny_release(
    "x86_64-unknown-linux-musl",
    "9f12ed4c49936e09b48bf862b595cde2fe64fcbd9d74dfacac6131ca824c8d5f",
  ),
};

const mbx_release = (target: string, sha256: string): ToolRelease => ({
  url: `https://github.com/jdx/mr-boxington/releases/download/v${MBX_VERSION}/mbx-${target}.tar.gz`,
  sha256,
  member: "mbx",
});

const MBX: ToolReleases = {
  "darwin-arm64": mbx_release(
    "aarch64-apple-darwin",
    "6bde64094dc8555e4ff4ce62176fba290ce8d1c95f2d97897ae1216dfc9cefa6",
  ),
  "linux-arm64": mbx_release(
    "aarch64-unknown-linux-musl",
    "e2cb5d95ecb2cf84dc6ae2de0d65b24e1078f21e5ca87dd3ad86627d09befdaf",
  ),
  "linux-x64": mbx_release(
    "x86_64-unknown-linux-musl",
    "2059df53825af2235946bb838b927b775e81a1268541e45edccce038020adfbc",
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
  // Not a static import: Rust jobs install mbx and wasm-pack before, or
  // without, `bun install`, so @playwright/test may not be installed yet.
  const { chromium } = await import("@playwright/test");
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
  mbx: () => install_binary("mbx", MBX),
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
