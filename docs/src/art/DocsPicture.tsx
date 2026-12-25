// A picture in a docs page: a labelled diagram in its own frame, or a section
// card's illustration. Pages get it from lib/rehype-docs-pictures.ts; the
// placements are in docs-pictures.ts.
import type { JSX } from "solid-js";

import { CellPicture } from "../cell/CellPicture.js";
import { CELL_PICTURES } from "../cell/pictures.js";
import { DOCS_CARD_ART, DOCS_DIAGRAMS } from "./docs-art.js";
import { FEATURE_DIAGRAMS } from "./docs-feature-art.js";
import { FORMULA_DIAGRAMS } from "./docs-formula-art.js";
import { GUIDE_DIAGRAMS } from "./docs-guide-art.js";
import { MECHANISM_DIAGRAMS } from "./docs-mechanisms.js";
import { REFERENCE_DIAGRAMS } from "./docs-reference-art.js";
import { RELEASE_DIAGRAMS } from "./docs-release-art.js";

/** Every diagram a docs page can place, by name. */
const DIAGRAMS: Readonly<Record<string, () => JSX.Element>> = {
  ...DOCS_DIAGRAMS,
  ...MECHANISM_DIAGRAMS,
  ...FEATURE_DIAGRAMS,
  ...FORMULA_DIAGRAMS,
  ...GUIDE_DIAGRAMS,
  ...REFERENCE_DIAGRAMS,
  ...RELEASE_DIAGRAMS,
};

/**
 * One docs picture. `card` draws a section card's illustration in the card's
 * art box; `name` draws a diagram in its own frame.
 */
export default function DocsPicture(
  props: Readonly<{ name?: string; card?: string }>,
): JSX.Element {
  if (props.card !== undefined) {
    if (Object.hasOwn(CELL_PICTURES, props.card))
      return <CellPicture name={props.card} class="sw-card__art" />;
    const Card = DOCS_CARD_ART[props.card];
    if (Card === undefined) throw new Error(`No docs card art named "${props.card}"`);
    return <Card class="sw-card__art" />;
  }
  if (props.name !== undefined && Object.hasOwn(CELL_PICTURES, props.name))
    return <CellPicture name={props.name} isFigure />;
  const Diagram = props.name === undefined ? undefined : DIAGRAMS[props.name];
  if (Diagram === undefined) throw new Error(`No docs diagram named "${props.name}"`);
  return (
    <figure class="sw-art-figure">
      <Diagram />
    </figure>
  );
}
