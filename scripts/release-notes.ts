import { RELEASES, releaseHref } from "../docs/src/lib/releases.js";
import { SITE_URL } from "../docs/src/lib/seo.js";
import { PUBLISHABLE_PACKAGE_ORDER, publishableIndex } from "./workspace-tooling.js";

/**
 * GitHub release notes for one Sheetwrite version, built from the CHANGELOG
 * sections that changesets writes for each package. The release groups the
 * entries by package; the docs release post stays the long-form record.
 */

export const GITHUB_REPOSITORY = "chh-ay/sheetwrite";
const REPOSITORY_URL = `https://github.com/${GITHUB_REPOSITORY}`;
const SHORT_COMMIT_LENGTH = 7;

/** Readers look for the core package first, then the engine, then the adapters. */
const RELEASE_NOTES_PACKAGE_ORDER: readonly string[] = [
  "@sheetwrite/core",
  "@sheetwrite/wasm",
  "@sheetwrite/formulas",
  "@sheetwrite/xlsx",
  "@sheetwrite/queries",
  "@sheetwrite/charts",
  "@sheetwrite/formula-assist",
  "@sheetwrite/react",
  "@sheetwrite/vue",
  "@sheetwrite/svelte",
];

const VERSION_HEADING = /^## (\d+\.\d+\.\d+)\s*$/;
const GROUP_HEADING = /^### (.+?)\s*$/;
const ENTRY_START = "- ";
const ENTRY_CONTINUATION = "  ";

/**
 * Changesets repeats a dependency bump in every dependent package. The change
 * itself is already listed under the package that changed.
 */
const DEPENDENCY_UPDATE_ENTRY = /^- Updated dependencies\b/;

/** `@changesets/changelog-github`: `- [#12](…) [`abc1234`](…) Thanks [@user](…)! - Summary`. */
const GITHUB_ENTRY =
  /^- (?:\[#(?<pull>\d+)\]\([^)]*\) ?)?(?:\[`(?<commit>[0-9a-f]+)`\]\([^)]*\) ?)?(?:Thanks (?<authors>.+?)! )?- (?<summary>.*)$/;
const GITHUB_AUTHOR = /\[@([^\]]+)\]/g;

/** `@changesets/cli/changelog`, used before 0.6.0: `- abc1234: Summary`. */
const COMMIT_ENTRY = /^- (?<commit>[0-9a-f]{7,40}): (?<summary>.*)$/;

export interface ChangelogEntry {
  readonly summary: string;
  /** Lines after the summary, without the list indentation. */
  readonly details: readonly string[];
  readonly pull?: number;
  readonly commit?: string;
  readonly authors: readonly string[];
}

export interface ChangelogGroup {
  /** The changesets heading, such as `Minor Changes`. */
  readonly heading: string;
  readonly entries: readonly ChangelogEntry[];
}

export interface ChangelogSection {
  readonly groups: readonly ChangelogGroup[];
  /** The version of the next older section, if the changelog has one. */
  readonly previousVersion?: string;
}

export interface PackageChangelog {
  readonly name: string;
  readonly section: ChangelogSection;
}

export interface ReleaseNotesLinks {
  /** The docs release post. */
  readonly docs?: string;
  /** The previous version and the GitHub comparison from it to this release. */
  readonly previous?: { readonly version: string; readonly compareUrl: string };
}

function parse_entry(lines: readonly string[]): ChangelogEntry {
  const [first_line = "", ...rest] = lines;
  const details = rest.map((line) =>
    line.startsWith(ENTRY_CONTINUATION) ? line.slice(ENTRY_CONTINUATION.length) : line.trim(),
  );
  while (details.length > 0 && details.at(-1) === "") details.pop();

  const github = GITHUB_ENTRY.exec(first_line)?.groups;
  if (github?.summary !== undefined) {
    return {
      summary: github.summary,
      details,
      ...(github.pull === undefined ? {} : { pull: Number(github.pull) }),
      ...(github.commit === undefined ? {} : { commit: github.commit }),
      authors: [...(github.authors ?? "").matchAll(GITHUB_AUTHOR)].map((match) => match[1] ?? ""),
    };
  }

  const legacy = COMMIT_ENTRY.exec(first_line)?.groups;
  if (legacy?.summary !== undefined && legacy.commit !== undefined) {
    return {
      summary: legacy.summary,
      details,
      commit: legacy.commit,
      authors: [],
    };
  }

  return {
    summary: first_line.slice(ENTRY_START.length),
    details,
    authors: [],
  };
}

/** Splits a group body into entries; each entry starts at a top-level list item. */
function parse_entries(lines: readonly string[]): ChangelogEntry[] {
  const entries: string[][] = [];
  for (const line of lines) {
    if (line.startsWith(ENTRY_START)) {
      entries.push([line]);
      continue;
    }
    entries.at(-1)?.push(line);
  }

  return entries
    .filter(([first_line = ""]) => !DEPENDENCY_UPDATE_ENTRY.test(first_line))
    .map(parse_entry);
}

/**
 * Reads the `## <version>` section of a changesets CHANGELOG. Dependency bump
 * entries are removed, and groups that are empty after that are dropped.
 */
export function changelogSection(changelog: string, version: string): ChangelogSection {
  const lines = changelog.split(/\r?\n/);
  const start = lines.findIndex((line) => VERSION_HEADING.exec(line)?.[1] === version);
  if (start === -1) throw new Error(`CHANGELOG has no section for ${version}`);

  const next_index = lines.findIndex((line, index) => index > start && VERSION_HEADING.test(line));
  const end = next_index === -1 ? lines.length : next_index;
  const previous_version =
    next_index === -1 ? undefined : VERSION_HEADING.exec(lines[next_index] ?? "")?.[1];

  const groups: ChangelogGroup[] = [];
  let heading: string | undefined;
  let body: string[] = [];
  const close_group = () => {
    if (heading === undefined) return;
    const entries = parse_entries(body);
    if (entries.length > 0) groups.push({ heading, entries });
  };
  for (const line of lines.slice(start + 1, end)) {
    const group_heading = GROUP_HEADING.exec(line)?.[1];
    if (group_heading === undefined) {
      body.push(line);
      continue;
    }
    close_group();
    heading = group_heading;
    body = [];
  }
  close_group();

  return {
    groups,
    ...(previous_version === undefined ? {} : { previousVersion: previous_version }),
  };
}

function release_notes_rank(name: string): number {
  const preferred = RELEASE_NOTES_PACKAGE_ORDER.indexOf(name);
  if (preferred !== -1) return preferred;

  // A new package goes after the known ones, in publication order.
  const published = publishableIndex(name);
  return (
    RELEASE_NOTES_PACKAGE_ORDER.length +
    (published === -1 ? PUBLISHABLE_PACKAGE_ORDER.length : published)
  );
}

/** Sorts packages into the order the release notes list them. */
export function byReleaseNotesOrder(
  left: { readonly name: string },
  right: { readonly name: string },
): number {
  return release_notes_rank(left.name) - release_notes_rank(right.name);
}

function entry_reference(entry: ChangelogEntry): string {
  const source =
    entry.pull !== undefined
      ? `#${entry.pull}`
      : entry.commit !== undefined
        ? `[${entry.commit.slice(0, SHORT_COMMIT_LENGTH)}](${REPOSITORY_URL}/commit/${entry.commit})`
        : undefined;
  const authors =
    entry.authors.length > 0
      ? `by ${entry.authors.map((author) => `@${author}`).join(", ")}`
      : undefined;
  const reference = [source, authors].filter((part) => part !== undefined).join(" ");
  return reference === "" ? "" : ` (${reference})`;
}

function render_entry(entry: ChangelogEntry, also_in: readonly string[]): string {
  const lines = [
    `${ENTRY_START}${entry.summary}${entry_reference(entry)}`,
    ...entry.details.map((line) => (line === "" ? "" : `${ENTRY_CONTINUATION}${line}`)),
  ];
  if (also_in.length > 0) {
    // Its own paragraph, so it does not read as part of the change's last sentence.
    lines.push("", `${ENTRY_CONTINUATION}_Also in ${package_list(also_in)}._`);
  }
  return lines.join("\n");
}

/** "`a`", "`a` and `b`", "`a`, `b` and `c`". */
function package_list(names: readonly string[]): string {
  const quoted = names.map((name) => `\`${name}\``);
  const last = quoted.pop();
  return quoted.length === 0 ? `${last}` : `${quoted.join(", ")} and ${last}`;
}

/** One changeset: changesets copies the same text and pull request into every package it names. */
function changeset_identity(entry: ChangelogEntry): string {
  return JSON.stringify([entry.pull ?? entry.commit ?? null, entry.summary, entry.details]);
}

const ALL_PACKAGES_HEADING = "All packages";

interface PlacedEntry {
  readonly entry: ChangelogEntry;
  readonly packages: string[];
}

interface NotesSection {
  readonly title: string;
  readonly groups: Map<string, PlacedEntry[]>;
}

/**
 * Lists each changeset once. An entry that every package in the release has
 * goes under "All packages"; any other entry goes under the first package
 * that has it, with the other packages named after it.
 */
function notes_sections(packages: readonly PackageChangelog[]): NotesSection[] {
  const ordered = [...packages].sort(byReleaseNotesOrder);
  const placed = new Map<string, { readonly heading: string; readonly placed: PlacedEntry }>();
  for (const { name, section } of ordered) {
    for (const group of section.groups) {
      for (const entry of group.entries) {
        const identity = changeset_identity(entry);
        const existing = placed.get(identity);
        if (existing === undefined) {
          placed.set(identity, {
            heading: group.heading,
            placed: { entry, packages: [name] },
          });
        } else if (!existing.placed.packages.includes(name)) {
          existing.placed.packages.push(name);
        }
      }
    }
  }

  const sections = new Map<string, NotesSection>(
    [ALL_PACKAGES_HEADING, ...ordered.map(({ name }) => name)].map((title) => [
      title,
      { title, groups: new Map() },
    ]),
  );
  for (const { heading, placed: entry } of placed.values()) {
    const [first_package = ALL_PACKAGES_HEADING] = entry.packages;
    const is_in_every_package = ordered.length > 1 && entry.packages.length === ordered.length;
    const title = is_in_every_package ? ALL_PACKAGES_HEADING : first_package;
    const groups = sections.get(title)?.groups;
    if (groups === undefined) throw new Error(`No release notes section for ${title}`);
    const entries = groups.get(heading) ?? [];
    entries.push(entry);
    groups.set(heading, entries);
  }
  return [...sections.values()].filter((section) => section.groups.size > 0);
}

const COUNT_WORDS = [
  "zero",
  "one",
  "two",
  "three",
  "four",
  "five",
  "six",
  "seven",
  "eight",
  "nine",
  "ten",
  "eleven",
  "twelve",
];

/**
 * Names every package released at this version, since packages without their
 * own changes have no section below. Packages move together, so a reader who
 * sees only one section should still update them all.
 */
function released_packages_line(packages: readonly PackageChangelog[], version: string): string {
  const ordered = [...packages].sort(byReleaseNotesOrder);
  const names = ordered.map(({ name }) => name);
  if (names.length === 1) return `${package_list(names)} is released at ${version}.`;

  const count = COUNT_WORDS[names.length] ?? String(names.length);
  const released = `All ${count} packages are released together at ${version}: ${package_list(names)}.`;
  const changed = ordered
    .filter(({ section }) => section.groups.length > 0)
    .map(({ name }) => name);
  if (changed.length === names.length || changed.length === 0) {
    return `${released} Update them together.`;
  }
  const subject =
    changed.length === 1
      ? `Only ${package_list(changed)} has`
      : `Only ${package_list(changed)} have`;
  const them = changed.length === 1 ? "it" : "them";
  return `${released} ${subject} user-facing changes; the others move with ${them} so their versions stay in step. Update them together.`;
}

/** GitHub rejects a release body longer than this many characters. */
export const GITHUB_RELEASE_BODY_LIMIT = 125_000;

/** Each package's CHANGELOG at its release tag. */
export function changelogUrl(name: string, version: string): string {
  return `${REPOSITORY_URL}/blob/${name}@${version}/packages/${name.replace(/^@sheetwrite\//, "")}/CHANGELOG.md`;
}

/**
 * Markdown body for the `v<version>` GitHub release. When the grouped entries
 * pass GitHub's body limit, the body links each package's CHANGELOG instead.
 */
export function renderReleaseNotes(
  packages: readonly PackageChangelog[],
  version: string,
  links: ReleaseNotesLinks,
): string {
  const footer: string[] = [];
  if (links.docs !== undefined) footer.push(`**Release notes:** ${links.docs}`);
  if (links.previous !== undefined) {
    footer.push(`**Changes since ${links.previous.version}:** ${links.previous.compareUrl}`);
  }
  const with_footer = (blocks: readonly string[]): string =>
    `${[...blocks, ...(footer.length > 0 ? ["---", ...footer] : [])].join("\n\n")}\n`;

  const released = released_packages_line(packages, version);
  const blocks: string[] = [released];
  for (const section of notes_sections(packages)) {
    blocks.push(`## ${section.title}`);
    for (const [heading, entries] of section.groups) {
      const rendered = entries.map(({ entry, packages: names }) =>
        render_entry(entry, section.title === ALL_PACKAGES_HEADING ? [] : names.slice(1)),
      );
      blocks.push(`### ${heading}`, rendered.join("\n"));
    }
  }
  const notes = with_footer(blocks);
  if (notes.length <= GITHUB_RELEASE_BODY_LIMIT) return notes;

  const changelogs = [...packages]
    .sort(byReleaseNotesOrder)
    .map(({ name }) => `${ENTRY_START}[\`${name}\`](${changelogUrl(name, version)})`);
  return with_footer([
    released,
    "## Package changelogs",
    "This release has more changes than a GitHub release can hold. Each package's CHANGELOG lists them.",
    changelogs.join("\n"),
  ]);
}

/** The docs post URL, only when the docs site has a post for this version. */
export function docsReleaseUrl(version: string): string | undefined {
  if (!RELEASES.some((release) => release.version === version)) return undefined;
  return `${SITE_URL}${releaseHref(version)}`;
}

export function compareUrl(baseTag: string, headTag: string): string {
  return `${REPOSITORY_URL}/compare/${baseTag}...${headTag}`;
}
