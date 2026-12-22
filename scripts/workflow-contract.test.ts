import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import {
  assertReviewedActionPins,
  parseWorkflowContract,
  type WorkflowContract,
  type WorkflowJob,
} from "./workflow-contract.js";

// The guard test runs about 40 real git commands in a temporary repository.
// They take about 5 s on a loaded machine, which is Bun's default test limit.
const GIT_REPOSITORY_TEST_TIMEOUT_MS = 30_000;

const root = resolve(import.meta.dir, "..");
const workflow_sources = {
  ci: readFileSync(resolve(root, ".github/workflows/ci.yml"), "utf8"),
  release: readFileSync(resolve(root, ".github/workflows/release.yml"), "utf8"),
  version: readFileSync(resolve(root, ".github/workflows/version.yml"), "utf8"),
  docs: readFileSync(resolve(root, ".github/workflows/docs-deploy.yml"), "utf8"),
} as const;

function workflows(): Readonly<Record<keyof typeof workflow_sources, WorkflowContract>> {
  return {
    ci: parseWorkflowContract(workflow_sources.ci, "CI workflow"),
    release: parseWorkflowContract(workflow_sources.release, "release workflow"),
    version: parseWorkflowContract(workflow_sources.version, "version workflow"),
    docs: parseWorkflowContract(workflow_sources.docs, "docs deployment workflow"),
  };
}

function job(workflow: keyof typeof workflow_sources, name: string): WorkflowJob {
  const found = workflows()[workflow].jobs[name];
  if (!found) throw new Error(`Missing ${workflow} job ${name}`);
  return found;
}

function step_run(found: WorkflowJob, name: string): string {
  const step = found.steps?.find((candidate) => candidate.name === name);
  if (!step?.run) throw new Error(`Missing step ${name}`);
  return step.run;
}

describe("CI and release workflow contracts", () => {
  it("requires every third-party workflow action to use its reviewed commit SHA", () => {
    const parsed = workflows();
    expect(() =>
      assertReviewedActionPins([
        { name: "CI", workflow: parsed.ci },
        { name: "release", workflow: parsed.release },
        { name: "version", workflow: parsed.version },
        { name: "docs deployment", workflow: parsed.docs },
      ]),
    ).not.toThrow();

    for (const [uses, message] of [
      ["actions/checkout@main", "must use a 40-character SHA"],
      [`unreviewed/action@${"0".repeat(40)}`, "action is not reviewed"],
      [`actions/checkout@${"1".repeat(40)}`, "uses unreviewed SHA"],
    ] as const) {
      const fixture = parseWorkflowContract(
        `jobs:\n  check:\n    steps:\n      - uses: ${uses}`,
        uses,
      );
      expect(() =>
        assertReviewedActionPins([{ name: uses, workflow: fixture }], {
          "actions/checkout": "0".repeat(40),
        }),
      ).toThrow(message);
    }
  });

  it("deploys production docs from no CI job", () => {
    // Production docs describe published packages; develop holds unreleased ones.
    for (const [name, ci_job] of Object.entries(workflows().ci.jobs)) {
      expect({ name, environment: ci_job.environment }).toEqual({ name, environment: undefined });
    }
  });

  it("builds docs with the toolchain versions CI tests", () => {
    const ci_env = workflows().ci.env ?? {};
    for (const [name, version] of Object.entries(workflows().docs.env ?? {})) {
      expect({ name, version }).toEqual({ name, version: ci_env[name] });
    }
  });
  it(
    "deploys only develop commits that npm already released",
    async () => {
      const guard = step_run(job("docs", "build"), "Require a released commit on develop");
      const repository = await mkdtemp(join(tmpdir(), "sheetwrite-docs-guard-"));
      // Outside the repository, so commits never pick it up.
      const output = `${repository}.output`;
      const git = (...args: string[]): string => {
        const result = Bun.spawnSync(["git", ...args], { cwd: repository, stdout: "pipe" });
        if (result.exitCode !== 0) throw new Error(`git ${args.join(" ")} failed`);
        return result.stdout.toString().trim();
      };
      const run_guard = (commit: string): number | null => {
        git("checkout", "--quiet", "--detach", commit);
        return Bun.spawnSync(["bash", "-e", "-c", guard], {
          cwd: repository,
          env: { ...process.env, GITHUB_OUTPUT: output },
          stdout: "pipe",
          stderr: "pipe",
        }).exitCode;
      };

      try {
        git("init", "--quiet");
        const commit = (message: string): string => {
          git("add", "--all");
          git(
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            message,
          );
          return git("rev-parse", "HEAD");
        };
        const changeset = join(repository, ".changeset", "feature.md");
        const core_package = join(repository, "packages", "core", "package.json");
        const set_version = (version: string) =>
          writeFile(core_package, `${JSON.stringify({ name: "@sheetwrite/core", version })}\n`);
        await mkdir(join(repository, ".changeset"));
        await mkdir(join(repository, "packages", "core"), { recursive: true });
        await writeFile(join(repository, ".changeset", "README.md"), "Changesets\n");
        // The guard runs the repository's own changeset script.
        await symlink(join(root, "scripts"), join(repository, "scripts"));
        await set_version("1.0.0");
        const released = commit("released 1.0.0");
        git("tag", "@sheetwrite/core@1.0.0");
        await writeFile(changeset, "---\n'@sheetwrite/core': minor\n---\n\nA feature.\n");
        const unreleased = commit("feature with a pending changeset");
        await rm(changeset);
        await set_version("1.1.0");
        const versioned = commit("version packages, not yet published");
        const unpublished_docs = commit("docs fix before publication");
        git("update-ref", "refs/remotes/origin/develop", unpublished_docs);

        // npm does not have 1.1.0 yet: only the 1.0.0 release may deploy.
        expect(run_guard(versioned)).not.toBe(0);
        expect(run_guard(unpublished_docs)).not.toBe(0);
        expect(run_guard(unreleased)).not.toBe(0);
        expect(run_guard(released)).toBe(0);
        expect(await readFile(output, "utf8")).toBe(`commit=${released}\n`);

        // The release workflow tags 1.1.0 after npm publishes it.
        git("checkout", "--quiet", "--detach", unpublished_docs);
        git("tag", "@sheetwrite/core@1.1.0");
        const docs_fix = commit("docs-only fix after publication");
        git("update-ref", "refs/remotes/origin/develop", docs_fix);
        git("checkout", "--quiet", "--detach", released);
        const unreviewed = commit("unreviewed branch");

        expect(run_guard(versioned)).toBe(0);
        expect(run_guard(docs_fix)).toBe(0);
        expect(run_guard(unreviewed)).not.toBe(0);

        // An empty changeset releases no package, so it does not block.
        git("checkout", "--quiet", "--detach", docs_fix);
        await writeFile(join(repository, ".changeset", "quiet.md"), "---\n---\n\nA build fix.\n");
        const empty_changeset = commit("build fix with an empty changeset");
        git("update-ref", "refs/remotes/origin/develop", empty_changeset);
        expect(run_guard(empty_changeset)).toBe(0);
      } finally {
        await rm(repository, { recursive: true, force: true });
        await rm(output, { force: true });
      }
    },
    GIT_REPOSITORY_TEST_TIMEOUT_MS,
  );

  it("lets Required CI pass only when every picked job passed and the rule skipped the others", () => {
    const required = job("ci", "required");
    const gate = required.steps?.find((step) => step.name === "Require every CI branch");
    if (!gate?.run) throw new Error("Missing Required CI gate command");
    const gate_command = gate.run;
    /** The results of the jobs behind each answer of Changed Paths. */
    const jobs_of = {
      UNIT_REQUIRED: ["UNIT_COVERAGE", "UNIT", "STATIC"],
      RUST_REQUIRED: ["RUST"],
      BENCH_REQUIRED: ["BENCH"],
      ARTIFACTS_REQUIRED: ["ARTIFACT_BUILD"],
      CONSUMERS_REQUIRED: ["PACKED", "BUNDLERS"],
      SIZE_REQUIRED: ["SIZE"],
      DOCS_REQUIRED: ["DOCS"],
      BROWSER_REQUIRED: ["BROWSER"],
      SWEEP_REQUIRED: ["SWEEP"],
    } as const;
    const all = (names: readonly string[], value: string) =>
      Object.fromEntries(names.map((name) => [name, value]));
    const always = ["CHANGES", "PREFLIGHT"];
    const env = {
      ...all([...always, ...Object.values(jobs_of).flat()], "success"),
      ...all(Object.keys(jobs_of), "true"),
    };
    // The step's own variables, so a job added to the gate has to be added here.
    expect(Object.keys(gate.env ?? {}).sort()).toEqual(Object.keys(env).sort());
    const exit_code = (overrides: Readonly<Record<string, string>>): number | null =>
      Bun.spawnSync(["bash", "-e", "-c", gate_command], {
        env: { ...env, ...overrides },
        stdout: "pipe",
        stderr: "pipe",
      }).exitCode;
    expect(exit_code({})).toBe(0);

    for (const [required, jobs] of Object.entries(jobs_of)) {
      expect([required, exit_code({ [required]: "false", ...all(jobs, "skipped") })]).toEqual([
        required,
        0,
      ]);
      // Changed Paths gave no answer.
      expect(exit_code({ [required]: "", ...all(jobs, "skipped") })).not.toBe(0);
      expect(exit_code({ [required]: "false" })).not.toBe(0);
    }

    for (const name of [...always, ...Object.values(jobs_of).flat()])
      for (const result of ["failure", "skipped", "cancelled", ""])
        expect([name, result, exit_code({ [name]: result })]).not.toEqual([name, result, 0]);
  });
  it("rejects every missing Vercel credential before invoking the deployment CLI", () => {
    const run = step_run(job("docs", "deploy"), "Deploy prebuilt production docs");
    const credentials = {
      VERCEL_TOKEN: "test-token",
      VERCEL_ORG_ID: "test-org",
      VERCEL_PROJECT_ID: "test-project",
    };
    const CLI_REACHED_EXIT_CODE = 42;
    const run_deployment = (env: Readonly<Record<string, string>>) =>
      Bun.spawnSync(["bash", "-e", "-c", `npx() { exit ${CLI_REACHED_EXIT_CODE}; }\n${run}`], {
        env,
        stdout: "pipe",
        stderr: "pipe",
      });
    expect(run_deployment(credentials).exitCode).toBe(CLI_REACHED_EXIT_CODE);
    for (const name of Object.keys(credentials)) {
      const result = run_deployment({ ...credentials, [name]: "" });
      expect(result.exitCode).toBe(1);
      expect(result.stdout.toString()).toContain(name);
      expect(result.stdout.toString()).not.toContain(credentials.VERCEL_TOKEN);
    }
    const missing_all = run_deployment({});
    expect(missing_all.exitCode).toBe(1);
    for (const name of Object.keys(credentials)) {
      expect(missing_all.stdout.toString()).toContain(name);
    }
  });
});
