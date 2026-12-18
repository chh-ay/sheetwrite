import { existsSync } from "node:fs";
import { chmod, copyFile, mkdir, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

import { runInherited } from "./script-io.js";
import { pinnedBinaryenDirectory } from "./wasm-opt-cache.js";
import {
  BINARYEN_VERSION,
  CARGO_AUDIT_VERSION,
  CARGO_LLVM_COV_VERSION,
  MBX_VERSION,
  WASM_PACK_VERSION,
} from "./workspace-tooling.js";

/**
 * Installs the reviewed tools that builds and checks run:
 *
 *   bun scripts/install-tools.ts wasm-pack     checksum-pinned wasm-pack, into Cargo's bin directory
 *   bun scripts/install-tools.ts rust-checks   checksum-pinned `typos` and `cargo-deny`, which
 *                                              `bun scripts/rust-lint.ts` runs, into the same place
 *   bun scripts/install-tools.ts mbx           checksum-pinned mbx (mr boxington), the Cargo
 *                                              compiler cache CI runs, into the same place
 *   bun scripts/install-tools.ts cargo-audit   checksum-pinned cargo-audit, into the same place
 *   bun scripts/install-tools.ts cargo-llvm-cov
 *                                              checksum-pinned cargo-llvm-cov, which the Rust
 *                                              coverage run needs, into the same place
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
  /** What the installed executable runs to print its version; `--version` when absent. */
  readonly versionArguments?: readonly string[];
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

const cargo_audit_release = (target: string, sha256: string): ToolRelease => {
  const name = `cargo-audit-${target}-v${CARGO_AUDIT_VERSION}`;
  return {
    url: `https://github.com/rustsec/rustsec/releases/download/cargo-audit%2Fv${CARGO_AUDIT_VERSION}/${name}.tgz`,
    sha256,
    member: `${name}/cargo-audit`,
  };
};

const CARGO_AUDIT: ToolReleases = {
  "darwin-arm64": cargo_audit_release(
    "aarch64-apple-darwin",
    "84101204e5b8013c9a8d7251766aebdef3e7fa1a3ef040cde44d65b48b8c4056",
  ),
  "linux-x64": cargo_audit_release(
    "x86_64-unknown-linux-musl",
    "4f01c74ed84b2dffd0b1d37012a62cdf2a92c96e25bdf8eec7fcc0d4d3eb7811",
  ),
};

const cargo_llvm_cov_release = (target: string, sha256: string): ToolRelease => ({
  url: `https://github.com/taiki-e/cargo-llvm-cov/releases/download/v${CARGO_LLVM_COV_VERSION}/cargo-llvm-cov-${target}.tar.gz`,
  sha256,
  member: "cargo-llvm-cov",
  // Run on its own, the executable expects Cargo's subcommand name first.
  versionArguments: ["llvm-cov", "--version"],
});

const CARGO_LLVM_COV: ToolReleases = {
  "darwin-arm64": cargo_llvm_cov_release(
    "aarch64-apple-darwin",
    "9e913b05b0c9760dd1149be824af3f57aa2f5123d546f6a15f200bd24f48ae21",
  ),
  "linux-x64": cargo_llvm_cov_release(
    "x86_64-unknown-linux-musl",
    "bbb821cd0a04d712d80a667724b86139373fdf534e51cdbf158ece6d90613267",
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
    "42cbf8b3de53dddfd61dc3bf769203e53fc58f54ffe8ed5f592bac3bca88eda6",
  ),
  "linux-arm64": mbx_release(
    "aarch64-unknown-linux-musl",
    "cf5754e9c8fb33559490cca4d05426568002e1416ac6a3233646bc7fe89fde64",
  ),
  "linux-x64": mbx_release(
    "x86_64-unknown-linux-musl",
    "e6aae938e4774173ae49cb37d3f45e5002d2294317b8219ed72698feb20deb9b",
  ),
};

/**
 * The binaryen release the wasm-opt cache runs; wasm-pack's own download (binaryen 130
 * for wasm-pack 0.15.1) is never used. No Windows entry: the wasm-opt cache does not run there.
 */
const BINARYEN: ToolReleases = {
  "darwin-arm64": binaryen_release(
    "arm64-macos",
    "59b85a599916ea2956cf2cd83d7daf26911b3aa695c2102bb1daf39b818d732c",
  ),
  "darwin-x64": binaryen_release(
    "x86_64-macos",
    "d79456af91d338282f04bce729445c84da569442b91fb1f0eab2c94175ed99ac",
  ),
  "linux-arm64": binaryen_release(
    "aarch64-linux",
    "9dee1c7735f4aaff2a18bd62b6087147f49dff66e709de436ffa7560a208c4df",
  ),
  "linux-x64": binaryen_release(
    "x86_64-linux",
    "1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd",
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
    await runInherited([destination, ...(release.versionArguments ?? ["--version"])]);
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
  "cargo-audit": () => install_binary("cargo-audit", CARGO_AUDIT),
  "cargo-llvm-cov": () => install_binary("cargo-llvm-cov", CARGO_LLVM_COV),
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
