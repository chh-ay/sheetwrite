import { existsSync } from "node:fs";
import { chmod, copyFile, mkdir, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

import { runInherited } from "./script-io.js";
import { pinnedBinaryenDirectory } from "./wasm-opt-cache.js";
import { BINARYEN_VERSION, MBX_VERSION, WASM_PACK_VERSION } from "./workspace-tooling.js";

/**
 * Installs the reviewed tools that builds and checks run:
 *
 *   bun scripts/install-tools.ts wasm-pack     checksum-pinned wasm-pack, into Cargo's bin directory
 *   bun scripts/install-tools.ts rust-checks   checksum-pinned `typos` and `cargo-deny`, which
 *                                              `bun scripts/rust-lint.ts` runs, into the same place
 *   bun scripts/install-tools.ts mbx           checksum-pinned mbx (mr boxington), the Cargo
 *                                              compiler cache CI runs, into the same place
 *   bun scripts/install-tools.ts chromium      the locked Playwright Chromium
 *   bun scripts/install-tools.ts wasm-opt      checksum-pinned binaryen, where the wasm-opt cache
 *                                              runs it (it also installs it on first use)
 */
interface ToolRelease {
  readonly url: string;
  readonly sha256: string;
  /**
   * The executable's path inside the archive; the installed file takes its name.
   * For binaryen, the release's top directory, which is unpacked whole.
   */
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

const binaryen_release = (target: string, sha256: string): ToolRelease => {
  const name = `binaryen-${BINARYEN_VERSION}`;
  return {
    url: `https://github.com/WebAssembly/binaryen/releases/download/${BINARYEN_VERSION}/${name}-${target}.tar.gz`,
    sha256,
    member: name,
  };
};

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

/**
 * The binaryen release wasm-pack 0.15.0 downloads for wasm-opt (it does not
 * check a digest). No Windows entry: the wasm-opt cache does not run there.
 */
const BINARYEN: ToolReleases = {
  "darwin-arm64": binaryen_release(
    "arm64-macos",
    "f2d962ff294b38ea3cfbbae8f6c728089d9375a57bac9a1880eb86779d6d3a84",
  ),
  "darwin-x64": binaryen_release(
    "x86_64-macos",
    "c0be7b448888f2c851a853ca19299b09d42cac8c3090c716d14cc8ec3c0ac849",
  ),
  "linux-arm64": binaryen_release(
    "aarch64-linux",
    "ad560204426015a815faa45693c83bef7d58677d38a39422c272a30ba4b6da2a",
  ),
  "linux-x64": binaryen_release(
    "x86_64-linux",
    "3dc677006555b355ea2da5e82602065a161d5e83eaefd3f759afa00b96e83212",
  ),
};

/** Downloads this platform's reviewed release of `name` and checks its digest. */
async function download_release(
  name: string,
  releases: ToolReleases,
): Promise<{ readonly release: ToolRelease; readonly archive: Uint8Array }> {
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
  return { release, archive };
}

/** Downloads a reviewed release, checks its digest and copies its executable into Cargo's bin. */
async function install_binary(name: string, releases: ToolReleases): Promise<void> {
  const { release, archive } = await download_release(name, releases);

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

/**
 * Unpacks the reviewed binaryen release, every tool and library, into
 * `pinnedBinaryenDirectory()`. It unpacks beside that directory and renames
 * into place, so a concurrent build sees the whole release or none of it.
 */
export async function installBinaryen(): Promise<void> {
  const { release, archive } = await download_release("binaryen", BINARYEN);
  const destination = pinnedBinaryenDirectory();
  const wasm_opt = join(destination, "bin", "wasm-opt");
  await mkdir(dirname(destination), { recursive: true });
  const temporary_root = await mkdtemp(`${destination}.partial-`);
  try {
    const archive_path = join(temporary_root, "release.tar.gz");
    const unpacked = join(temporary_root, "release");
    await writeFile(archive_path, archive);
    await mkdir(unpacked);
    await runInherited([
      "tar",
      "-xzf",
      archive_path,
      "-C",
      unpacked,
      "--strip-components=1",
      release.member,
    ]);
    await rename(unpacked, destination).catch((error: unknown) => {
      // A concurrent build installed the same release first.
      if (!existsSync(wasm_opt)) throw error;
    });
  } finally {
    await rm(temporary_root, { recursive: true, force: true });
  }
  await runInherited([wasm_opt, "--version"]);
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
  "wasm-opt": installBinaryen,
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
