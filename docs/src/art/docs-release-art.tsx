// The visual summary of each release post: one tile per highlight, led by its
// number or its one-word change. The words live with each release in
// lib/releases.ts.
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

/** Release summaries by the name a placement uses: `release-<version>`. */
export const RELEASE_DIAGRAMS: Readonly<Record<string, () => JSX.Element>> = {
  ...Object.fromEntries(
    RELEASES.map((release) => [
      `release-${release.version}`,
      () => <ReleaseSummary release={release} />,
    ]),
  ),
};
