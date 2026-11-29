// The visual summary of each release post: one tile per highlight, led by its
// number or its one-word change, and for the Releases index one card per
// release with its headline. The words live with each release in
// lib/releases.ts, so a release added there shows in both figures.
import type { JSX } from "solid-js";

import { RELEASES, type Release } from "../lib/releases.js";
import { TileFigure } from "./blueprint-layouts.js";

/** A release's highlights as blueprint tiles: the change as the title, under what it is about. */
function ReleaseSummary(props: Readonly<{ release: Release }>) {
  return (
    <TileFigure
      columns={3}
      narrowColumns={2}
      text={{
        title: `Sheetwrite ${props.release.version} at a glance`,
        description: props.release.figure.tiles
          .map(([lead, title, lines]) => `${title}: ${lead}. ${lines.join(" ")}`)
          .join(" "),
      }}
      tiles={props.release.figure.tiles.map(([lead, title, lines]) => ({
        eyebrow: title,
        title: lead,
        lines,
      }))}
    />
  );
}

/**
 * The Releases index: one card per release, newest first, with its headline.
 * When the cards don't fill the last row, the newest release takes the short
 * row at the top, so the grid never ends on a lone card.
 */
function ReleaseHeadlines() {
  return (
    <TileFigure
      columns={4}
      narrowColumns={2}
      shortRowFirst
      text={{
        title: "The headline of each release",
        description: RELEASES.map(
          ({
            version,
            figure: {
              headline: [title, lines],
            },
          }) => `${version}: ${title}. ${lines.join(" ")}`,
        ).join(" "),
      }}
      tiles={RELEASES.map(
        ({
          version,
          figure: {
            headline: [title, lines],
          },
        }) => ({
          eyebrow: version,
          title,
          lines,
        }),
      )}
    />
  );
}

/** Release summaries by the name a placement uses: `release-<version>`, and `releases` for the index. */
export const RELEASE_DIAGRAMS: Readonly<Record<string, () => JSX.Element>> = {
  ...Object.fromEntries(
    RELEASES.map((release) => [
      `release-${release.version}`,
      () => <ReleaseSummary release={release} />,
    ]),
  ),
  releases: ReleaseHeadlines,
};
